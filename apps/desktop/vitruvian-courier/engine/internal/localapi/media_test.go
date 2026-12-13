// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package localapi_test

import (
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"image"
	"image/color"
	"image/gif"
	"image/jpeg"
	"image/png"
	"io"
	"math/rand"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/stretchr/testify/require"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/ids"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/localapi"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/store"
)

// noiseImage is w×h of seeded random pixels: it compresses badly, so it is big however it is saved.
func noiseImage(w, h int) *image.RGBA {
	rng := rand.New(rand.NewSource(1))
	img := image.NewRGBA(image.Rect(0, 0, w, h))
	for i := 0; i < len(img.Pix); i += 4 {
		img.Pix[i], img.Pix[i+1], img.Pix[i+2], img.Pix[i+3] = byte(rng.Intn(256)), byte(rng.Intn(256)), byte(rng.Intn(256)), 255
	}
	return img
}

func encodePNG(t *testing.T, img image.Image) []byte {
	t.Helper()
	var b bytes.Buffer
	require.NoError(t, png.Encode(&b, img))
	return b.Bytes()
}

func encodeJPEG(t *testing.T, img image.Image) []byte {
	t.Helper()
	var b bytes.Buffer
	require.NoError(t, jpeg.Encode(&b, img, &jpeg.Options{Quality: 95}))
	return b.Bytes()
}

// fakeWebP is a WebP's header (VP8X) saying w×h, padded to size bytes: enough for the sizes the endpoint reads.
func fakeWebP(w, h, size int) []byte {
	b := make([]byte, size)
	copy(b, "RIFF")
	binary.LittleEndian.PutUint32(b[4:], uint32(size-8))
	copy(b[8:], "WEBPVP8X")
	binary.LittleEndian.PutUint32(b[16:], 10)
	b[24], b[25], b[26] = byte(w-1), byte((w-1)>>8), byte((w-1)>>16)
	b[27], b[28], b[29] = byte(h-1), byte((h-1)>>8), byte((h-1)>>16)
	return b
}

// mediaGet is one request to GET /v1/media/{name}, with secret as its bearer token (none when empty).
func mediaGet(t *testing.T, w *world, secret, name string, q url.Values) (*http.Response, []byte) {
	t.Helper()
	u := strings.TrimSuffix(w.url, localapi.MCPPath) + localapi.MediaPathPrefix + name
	if len(q) > 0 {
		u += "?" + q.Encode()
	}
	req, err := http.NewRequest(http.MethodGet, u, nil)
	require.NoError(t, err)
	if secret != "" {
		req.Header.Set("Authorization", "Bearer "+secret)
	}
	resp, err := (&http.Client{Transport: &http.Transport{DisableKeepAlives: true}}).Do(req)
	require.NoError(t, err)
	defer resp.Body.Close()
	b, err := io.ReadAll(resp.Body)
	require.NoError(t, err)
	return resp, b
}

func query(kv ...string) url.Values {
	q := url.Values{}
	for i := 0; i < len(kv); i += 2 {
		q.Set(kv[i], kv[i+1])
	}
	return q
}

func (w *world) putMedia(t *testing.T, data []byte) string {
	t.Helper()
	hash, err := w.media.Put(data)
	require.NoError(t, err)
	return hash
}

func requireError(t *testing.T, resp *http.Response, body []byte, status int, code string) {
	t.Helper()
	require.Equal(t, status, resp.StatusCode, string(body))
	var e map[string]string
	require.NoError(t, json.Unmarshal(body, &e), string(body))
	require.Equal(t, code, e["error"])
}

func TestMediaServesOriginalUntouchedWithoutLimits(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	for name, data := range map[string][]byte{
		"png":  encodePNG(t, noiseImage(1600, 1200)),
		"jpeg": encodeJPEG(t, noiseImage(800, 600)),
	} {
		hash := w.putMedia(t, data)
		resp, body := mediaGet(t, w, secret, hash, nil)
		require.Equal(t, http.StatusOK, resp.StatusCode, name)
		require.Equal(t, data, body, "%s: byte for byte", name)
		require.Equal(t, "image/"+name, resp.Header.Get("Content-Type"))
		require.Equal(t, "nosniff", resp.Header.Get("X-Content-Type-Options"))
		require.Equal(t, "private, max-age=300", resp.Header.Get("Cache-Control"))
	}
}

func TestMediaPassesThroughAnImageThatAlreadyFits(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	small := encodePNG(t, noiseImage(40, 30))
	hash := w.putMedia(t, small)
	resp, body := mediaGet(t, w, secret, hash, query("maxDim", "512", "maxBytes", "700000"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Equal(t, small, body, "lossless: still the PNG, not a JPEG")
	require.Equal(t, "image/png", resp.Header.Get("Content-Type"))
	require.Equal(t, "nosniff", resp.Header.Get("X-Content-Type-Options"))
}

func TestMediaResizesToMaxDimKeepingShape(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	hash := w.putMedia(t, encodePNG(t, noiseImage(1600, 1200)))
	resp, body := mediaGet(t, w, secret, hash, query("maxDim", "400"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Equal(t, "image/jpeg", resp.Header.Get("Content-Type"))
	require.Equal(t, "nosniff", resp.Header.Get("X-Content-Type-Options"))
	cfg, err := jpeg.DecodeConfig(bytes.NewReader(body))
	require.NoError(t, err)
	require.Equal(t, image.Point{400, 300}, image.Point{cfg.Width, cfg.Height})

	// Below the smallest allowed maxDim it is clamped to it, not refused.
	resp, body = mediaGet(t, w, secret, hash, query("maxDim", "1"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	cfg, err = jpeg.DecodeConfig(bytes.NewReader(body))
	require.NoError(t, err)
	require.Equal(t, 64, cfg.Width)
}

func TestMediaEnforcesMaxBytes(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	hash := w.putMedia(t, encodePNG(t, noiseImage(1600, 1200)))
	for _, limit := range []int{700000, 100000, 8192} {
		resp, body := mediaGet(t, w, secret, hash, query("maxBytes", strconv.Itoa(limit)))
		require.Equal(t, http.StatusOK, resp.StatusCode, limit)
		require.LessOrEqual(t, len(body), limit)
		_, err := jpeg.Decode(bytes.NewReader(body))
		require.NoError(t, err)
		require.Equal(t, strconv.Itoa(len(body)), resp.Header.Get("Content-Length"))
	}
	// Both limits at once.
	resp, body := mediaGet(t, w, secret, hash, query("maxDim", "300", "maxBytes", "20000"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.LessOrEqual(t, len(body), 20000)
	cfg, err := jpeg.DecodeConfig(bytes.NewReader(body))
	require.NoError(t, err)
	require.LessOrEqual(t, max(cfg.Width, cfg.Height), 300)
}

func TestMediaFlattensTransparencyToWhite(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	clear := image.NewNRGBA(image.Rect(0, 0, 400, 400)) // fully transparent
	hash := w.putMedia(t, encodePNG(t, clear))
	resp, body := mediaGet(t, w, secret, hash, query("maxDim", "100"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	img, err := jpeg.Decode(bytes.NewReader(body))
	require.NoError(t, err)
	r, g, b, _ := img.At(50, 50).RGBA()
	require.Greater(t, r>>8, uint32(240))
	require.Greater(t, g>>8, uint32(240))
	require.Greater(t, b>>8, uint32(240))
}

func TestMediaGIF(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	pal := color.Palette{color.White, color.Black}
	frame := func(c uint8) *image.Paletted {
		p := image.NewPaletted(image.Rect(0, 0, 300, 300), pal)
		for i := range p.Pix {
			p.Pix[i] = c
		}
		return p
	}
	var buf bytes.Buffer
	require.NoError(t, gif.EncodeAll(&buf, &gif.GIF{Image: []*image.Paletted{frame(0), frame(1)}, Delay: []int{5, 5}}))
	hash := w.putMedia(t, buf.Bytes())

	resp, body := mediaGet(t, w, secret, hash, query("maxDim", "2048"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Equal(t, buf.Bytes(), body, "it fits: the animation is untouched")
	require.Equal(t, "image/gif", resp.Header.Get("Content-Type"))

	resp, body = mediaGet(t, w, secret, hash, query("maxDim", "64"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Equal(t, "image/jpeg", resp.Header.Get("Content-Type"), "too big: a still of the first frame")
	cfg, err := jpeg.DecodeConfig(bytes.NewReader(body))
	require.NoError(t, err)
	require.Equal(t, 64, cfg.Width)
}

// Go has no WebP decoder here: a WebP that fits is served as it is, one that doesn't is 422.
func TestMediaWebPIsServedOnlyWhenItFits(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	small := fakeWebP(200, 100, 2000)
	hash := w.putMedia(t, small)

	resp, body := mediaGet(t, w, secret, hash, nil)
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Equal(t, small, body)
	require.Equal(t, "image/webp", resp.Header.Get("Content-Type"))
	require.Equal(t, "nosniff", resp.Header.Get("X-Content-Type-Options"))

	resp, body = mediaGet(t, w, secret, hash, query("maxDim", "512", "maxBytes", "8192"))
	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Equal(t, small, body)

	resp, body = mediaGet(t, w, secret, hash, query("maxDim", "64")) // 200 px wide
	requireError(t, resp, body, http.StatusUnprocessableEntity, "unprocessable")

	big := w.putMedia(t, fakeWebP(100, 100, 20000))
	resp, body = mediaGet(t, w, secret, big, query("maxBytes", "8192"))
	requireError(t, resp, body, http.StatusUnprocessableEntity, "unprocessable")
}

func TestMediaRefusals(t *testing.T) {
	w := newWorld(t, 1)
	_, secret := w.token(t, false)
	good := w.putMedia(t, encodePNG(t, noiseImage(40, 30)))

	t.Run("invalid hash is 400", func(t *testing.T) {
		for _, name := range []string{"nope", strings.Repeat("A", 64), good[:63], good + "0", "..%2f..%2fetc"} {
			resp, body := mediaGet(t, w, secret, name, nil)
			requireError(t, resp, body, http.StatusBadRequest, "bad_request")
		}
	})
	t.Run("unknown hash is 404", func(t *testing.T) {
		resp, body := mediaGet(t, w, secret, strings.Repeat("0", 64), nil)
		requireError(t, resp, body, http.StatusNotFound, "not_found")
	})
	t.Run("a store that isn't set is 404", func(t *testing.T) {
		bare := storeOnly(t)
		_, tok := bare.token(t, false)
		resp, body := mediaGet(t, bare, tok, good, nil)
		requireError(t, resp, body, http.StatusNotFound, "not_found")
	})
	t.Run("not an image is 415", func(t *testing.T) {
		for name, data := range map[string][]byte{
			"text": []byte("just some text, not a picture"),
			"pdf":  []byte("%PDF-1.7\n1 0 obj\n"),
			"html": []byte("<html><script>alert(1)</script></html>"),
			"ogg":  append([]byte("OggS"), make([]byte, 64)...),
		} {
			resp, body := mediaGet(t, w, secret, w.putMedia(t, data), nil)
			requireError(t, resp, body, http.StatusUnsupportedMediaType, "unsupported_media_type")
			require.NotContains(t, string(body), "alert", name)
		}
	})
	t.Run("a source over 25 MiB is 413", func(t *testing.T) {
		data := encodePNG(t, noiseImage(40, 30))
		data = append(data, make([]byte, 25<<20)...) // still a PNG by its bytes, but too big
		resp, body := mediaGet(t, w, secret, w.putMedia(t, data), nil)
		requireError(t, resp, body, http.StatusRequestEntityTooLarge, "payload_too_large")
	})
	t.Run("bad parameter is 400", func(t *testing.T) {
		resp, body := mediaGet(t, w, secret, good, query("maxDim", "big"))
		requireError(t, resp, body, http.StatusBadRequest, "bad_request")
		resp, body = mediaGet(t, w, secret, good, query("maxBytes", "1.5"))
		requireError(t, resp, body, http.StatusBadRequest, "bad_request")
	})
	t.Run("a POST is 405", func(t *testing.T) {
		u := strings.TrimSuffix(w.url, localapi.MCPPath) + localapi.MediaPathPrefix + good
		req, err := http.NewRequest(http.MethodPost, u, nil)
		require.NoError(t, err)
		req.Header.Set("Authorization", "Bearer "+secret)
		resp, err := http.DefaultClient.Do(req)
		require.NoError(t, err)
		resp.Body.Close()
		require.Equal(t, http.StatusMethodNotAllowed, resp.StatusCode)
	})
}

func TestMediaNeedsAToken(t *testing.T) {
	w := newWorld(t, 1)
	hash := w.putMedia(t, encodePNG(t, noiseImage(40, 30)))
	resp, _ := mediaGet(t, w, "", hash, nil)
	require.Equal(t, http.StatusUnauthorized, resp.StatusCode)
	resp, _ = mediaGet(t, w, "not-a-real-token", hash, nil)
	require.Equal(t, http.StatusUnauthorized, resp.StatusCode)
	require.NotEqual(t, "image/png", resp.Header.Get("Content-Type"), "no image bytes for a refused request")
}

// An image or sticker whose content is ours carries the media ID GET /v1/media/{hash} serves; one that isn't ours,
// or isn't a hash, carries none.
func TestListMessagesGivesAttachmentIDs(t *testing.T) {
	w := newWorld(t, 1)
	hash := w.putMedia(t, encodePNG(t, noiseImage(40, 30)))
	at := time.Now().Add(time.Hour).Truncate(time.Millisecond)
	put := func(i int, id, typ string, content map[string]any) {
		t.Helper()
		b, err := json.Marshal(content)
		require.NoError(t, err)
		ins, err := w.s.InsertEvent(context.Background(), store.Event{
			RoomID: w.room, EventID: id, Sender: contact, Type: typ, Content: b,
			TS: at.Add(time.Duration(i) * time.Second), Status: "sent",
		})
		require.NoError(t, err)
		require.True(t, ins)
	}
	ours := string(ids.ContentURI(hash))
	put(1, "$img", "m.room.message", map[string]any{"msgtype": "m.image", "body": "p.png", "url": ours, "info": map[string]any{"mimetype": "image/png"}})
	put(2, "$sticker", "m.sticker", map[string]any{"body": "wave", "url": ours, "info": map[string]any{"mimetype": "image/png"}})
	put(3, "$foreign", "m.room.message", map[string]any{"msgtype": "m.image", "body": "f.png", "url": "mxc://matrix.org/abc"})
	put(4, "$invalid", "m.room.message", map[string]any{"msgtype": "m.image", "body": "i.png", "url": "mxc://courier.local/../etc"})
	put(5, "$nourl", "m.room.message", map[string]any{"msgtype": "m.image", "body": "n.png"})
	put(6, "$file", "m.room.message", map[string]any{"msgtype": "m.file", "body": "d.pdf", "url": ours})

	var p struct {
		Messages []struct {
			ID          string `json:"id"`
			Attachments []map[string]any
		} `json:"messages"`
	}
	ok(t, w.session(t, false), "list_messages", map[string]any{"chatID": w.room}, &p)
	got := map[string]string{}
	for _, m := range p.Messages {
		for _, a := range m.Attachments {
			id, _ := a["id"].(string)
			got[m.ID] = id
			if id == "" {
				_, has := a["id"]
				require.False(t, has, "an empty id is left out, not sent as \"\"")
			}
		}
	}
	require.Equal(t, map[string]string{"$img": hash, "$sticker": hash, "$foreign": "", "$invalid": "", "$nourl": "", "$file": ""}, got)
}
