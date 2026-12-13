// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package main

import (
	"container/list"
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"strings"
	"sync"
	"time"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
)

// Picture limits. A page may be at most 262,144 bytes (UILimits.maxTreeBytes) and a protocol line at most
// 1,048,576 bytes, so thumbnails are small and counted, and the full picture is capped well under the line limit.
const (
	thumbMaxDim   = 400
	thumbMaxBytes = 24000
	// pageImageBudget is the most base64 picture text one page may carry, across all its messages. It leaves
	// about 120 KB of the page limit for everything else (at most 150 message bubbles, the header and footer).
	pageImageBudget = 140 * 1024

	fullMaxDim   = 2048
	fullMaxBytes = 650000
	// fullFallbackMaxBytes is the most raw picture bytes sent when Courier cannot shrink one (a WebP): 680,000
	// bytes is 906,668 base64 characters, under the line limit with room for the envelope.
	fullFallbackMaxBytes = 680000

	thumbCacheEntries = 64
	imageRefEntries   = 256
	thumbFailureTTL   = 30 * time.Second
	// thumbFetchWindow bounds the time one page render spends fetching thumbnails.
	thumbFetchWindow = 4 * time.Second
)

// imageRef is what a tap on an img_ block needs to fetch and caption the full picture.
type imageRef struct {
	hash      string
	fileName  string
	sender    string
	timestamp string
}

type thumb struct {
	dataURI string
	mime    string
}

// mediaCache holds the small, bounded tables behind inline pictures: thumbnails by media hash, the block id of
// each picture shown, and the hashes whose thumbnail recently failed. It is safe for concurrent use.
type mediaCache struct {
	mu     sync.Mutex
	thumbs map[string]*list.Element // hash -> element whose Value is *thumbEntry
	thumbL *list.List
	refs   map[string]*list.Element // block id -> element whose Value is *refEntry
	refL   *list.List
	failed map[string]time.Time
}

type thumbEntry struct {
	hash string
	thumb
}

type refEntry struct {
	id string
	imageRef
}

func newMediaCache() *mediaCache {
	return &mediaCache{
		thumbs: make(map[string]*list.Element),
		thumbL: list.New(),
		refs:   make(map[string]*list.Element),
		refL:   list.New(),
		failed: make(map[string]time.Time),
	}
}

func (c *mediaCache) getThumb(hash string) (thumb, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	el, ok := c.thumbs[hash]
	if !ok {
		return thumb{}, false
	}
	c.thumbL.MoveToFront(el)
	return el.Value.(*thumbEntry).thumb, true
}

func (c *mediaCache) putThumb(hash string, t thumb) {
	c.mu.Lock()
	defer c.mu.Unlock()
	delete(c.failed, hash)
	if el, ok := c.thumbs[hash]; ok {
		el.Value.(*thumbEntry).thumb = t
		c.thumbL.MoveToFront(el)
		return
	}
	c.thumbs[hash] = c.thumbL.PushFront(&thumbEntry{hash: hash, thumb: t})
	for c.thumbL.Len() > thumbCacheEntries {
		oldest := c.thumbL.Back()
		c.thumbL.Remove(oldest)
		delete(c.thumbs, oldest.Value.(*thumbEntry).hash)
	}
}

func (c *mediaCache) markFailed(hash string, now time.Time) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if len(c.failed) >= imageRefEntries {
		for k, at := range c.failed {
			if now.Sub(at) > thumbFailureTTL {
				delete(c.failed, k)
			}
		}
		if len(c.failed) >= imageRefEntries {
			c.failed = make(map[string]time.Time)
		}
	}
	c.failed[hash] = now
}

func (c *mediaCache) recentlyFailed(hash string, now time.Time) bool {
	c.mu.Lock()
	defer c.mu.Unlock()
	at, ok := c.failed[hash]
	return ok && now.Sub(at) < thumbFailureTTL
}

func (c *mediaCache) putRef(id string, ref imageRef) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if el, ok := c.refs[id]; ok {
		el.Value.(*refEntry).imageRef = ref
		c.refL.MoveToFront(el)
		return
	}
	c.refs[id] = c.refL.PushFront(&refEntry{id: id, imageRef: ref})
	for c.refL.Len() > imageRefEntries {
		oldest := c.refL.Back()
		c.refL.Remove(oldest)
		delete(c.refs, oldest.Value.(*refEntry).id)
	}
}

func (c *mediaCache) ref(id string) (imageRef, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	el, ok := c.refs[id]
	if !ok {
		return imageRef{}, false
	}
	c.refL.MoveToFront(el)
	return el.Value.(*refEntry).imageRef, true
}

// imageBlockID is the deterministic block id of the picture on message messageID: "img_" and 32 hex digits.
func imageBlockID(messageID, hash string) string {
	sum := sha256.Sum256([]byte(messageID + "\x00" + hash))
	return "img_" + hex.EncodeToString(sum[:16])
}

func isImageBlockID(id string) bool {
	return len(id) == 36 && strings.HasPrefix(id, "img_")
}

func dataURI(mime string, data []byte) string {
	return "data:" + mime + ";base64," + base64.StdEncoding.EncodeToString(data)
}

// inlinePicture is the picture chosen for one message.
type inlinePicture struct {
	attachment int // index in the message's Attachments
	blockID    string
	dataURI    string
	alt        string
}

// firstPictureAttachment is the index of the first image or sticker of m that Courier can serve, or -1.
func firstPictureAttachment(m Message) int {
	for i, a := range m.Attachments {
		if (a.Type == "image" || a.Type == "sticker") && strings.TrimSpace(a.ID) != "" {
			return i
		}
	}
	return -1
}

func pictureAlt(a Attachment) string {
	if name := strings.TrimSpace(a.FileName); name != "" {
		return name
	}
	if a.Type == "sticker" {
		return "Sticker"
	}
	return "Image"
}

// inlinePictures picks thumbnails for the messages of a page, newest first, until the page's picture budget is
// spent. msgs are in reading order (oldest first); the result maps an index of msgs to its picture. A message
// whose thumbnail cannot be had (not cached, fetch failed, or over the budget) has no entry and is drawn as text.
func (st *extensionState) inlinePictures(app *toolkit.App, msgs []Message, senderOf func(Message) string) map[int]inlinePicture {
	if !app.Supports(toolkit.FeatureImagePreview) || !app.Supports(toolkit.FeatureMessages) {
		return nil
	}
	var out map[int]inlinePicture
	used := make(map[string]bool)
	spent := 0
	ctx, cancel := context.WithTimeout(context.Background(), thumbFetchWindow)
	defer cancel()
	for i := len(msgs) - 1; i >= 0; i-- {
		m := msgs[i]
		ai := firstPictureAttachment(m)
		if ai < 0 {
			continue
		}
		att := m.Attachments[ai]
		id := imageBlockID(m.ID, att.ID)
		if used[id] {
			continue
		}
		t, ok := st.media.getThumb(att.ID)
		if !ok {
			if st.deps.Offline || st.media.recentlyFailed(att.ID, st.now()) || ctx.Err() != nil {
				continue
			}
			data, mime, err := st.client.FetchMedia(ctx, att.ID, thumbMaxDim, thumbMaxBytes)
			if err != nil || len(data) == 0 || len(data) > thumbMaxBytes+4096 {
				if err == nil || !errors.Is(err, context.Canceled) {
					st.media.markFailed(att.ID, st.now())
				}
				continue
			}
			t = thumb{dataURI: dataURI(mime, data), mime: mime}
			st.media.putThumb(att.ID, t)
		}
		if spent+len(t.dataURI) > pageImageBudget {
			continue
		}
		spent += len(t.dataURI)
		used[id] = true
		st.media.putRef(id, imageRef{
			hash:      att.ID,
			fileName:  strings.TrimSpace(att.FileName),
			sender:    senderOf(m),
			timestamp: formatMessageTime(m.Timestamp),
		})
		if out == nil {
			out = make(map[int]inlinePicture)
		}
		out[i] = inlinePicture{attachment: ai, blockID: id, dataURI: t.dataURI, alt: pictureAlt(att)}
	}
	return out
}

// pictureCaption is what a message with an inline picture says in words: its own text, or else the attachments
// besides the picture. It is empty for a captionless message with only the picture.
func pictureCaption(m Message, pictureIndex int) string {
	if text := strings.TrimSpace(m.Text); text != "" {
		return text
	}
	var labels []string
	for i, a := range m.Attachments {
		if i == pictureIndex {
			continue
		}
		label := a.FileName
		if label == "" {
			label = a.Type
		}
		if label == "" {
			label = "file"
		}
		labels = append(labels, "[Attachment: "+label+"]")
	}
	return strings.Join(labels, " ")
}

// previewFor answers a press on the picture of block id: the full picture, shown large. A picture that cannot be
// had is said in words on the page, never a crash.
func (st *extensionState) previewFor(app *toolkit.App, panelID, blockID string) (toolkit.PanelAnswer, bool) {
	ref, ok := st.media.ref(blockID)
	if !ok {
		return toolkit.Keep(), true
	}
	fail := func(msg string) (toolkit.PanelAnswer, bool) {
		st.errMsg = msg
		st.notice = ""
		return st.pageAnswerFor(app, panelID), true
	}
	if st.deps.Offline || st.token == "" {
		return fail("Pair with Vitruvian Courier first to open pictures.")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	data, mime, err := st.client.FetchMedia(ctx, ref.hash, fullMaxDim, fullMaxBytes)
	if errors.Is(err, ErrMediaTooLarge) {
		// Courier could not shrink it (an animated or odd WebP): the original is sent only when it fits.
		data, mime, err = st.client.FetchMedia(ctx, ref.hash, 0, 0)
		if err == nil && len(data) > fullFallbackMaxBytes {
			err = ErrMediaTooLarge
		}
	}
	if err != nil {
		if errors.Is(err, ErrMediaTooLarge) {
			return fail("That picture is too large to open here. Open it in Courier.")
		}
		return fail("Could not open the picture: " + err.Error())
	}
	title := ref.fileName
	if title == "" {
		title = "Image"
	}
	parts := make([]string, 0, 2)
	if ref.sender != "" {
		parts = append(parts, ref.sender)
	}
	if ref.timestamp != "" {
		parts = append(parts, ref.timestamp)
	}
	st.errMsg = ""
	return toolkit.Preview(toolkit.UIImagePreview{
		Source:  dataURI(mime, data),
		Title:   title,
		Caption: strings.Join(parts, " · "),
	}), true
}
