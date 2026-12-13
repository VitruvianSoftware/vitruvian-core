// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package localapi

import (
	"bytes"
	"encoding/binary"
	"errors"
	"image"
	"image/color"
	"image/draw"
	"image/gif"
	"image/jpeg"
	_ "image/png" // registers the PNG decoder for image.Decode
	"io"
	"net/http"
	"os"
	"strconv"
	"time"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/media"
)

// GET /v1/media/{hash}: the bytes of one image attachment, for a client that wants to show it (the attachment's
// "id" in a message is that hash). Same guards and tokens as the other endpoints.
//
//   - Only images are served (PNG, JPEG, GIF, WebP), told by their bytes, never by the stored MIME type. Anything
//     else is 415, so this can't be used to read a document or a voice note.
//   - With neither ?maxDim nor ?maxBytes the original bytes come back untouched.
//   - With them, an image that already fits (its longest side <= maxDim and its size <= maxBytes) still comes back
//     untouched. Otherwise it is scaled down, keeping its shape, and re-encoded as a JPEG (transparency becomes
//     white), at falling quality and then smaller sizes until it is no bigger than maxBytes.
//   - Go's standard library has no WebP decoder, and this repo takes no new dependency for one. A WebP that fits is
//     served as it is; one that does not fit (or whose size can't be read) is 422, never a guess. An animated GIF
//     that does not fit becomes a still JPEG of its first frame.
//   - The picture's EXIF orientation is not applied when re-encoding.

const (
	// MediaPathPrefix is where GET /v1/media/{hash} is served.
	MediaPathPrefix = "/v1/media/"

	mediaMaxSourceBytes int64 = 25 << 20 // a larger blob is 413, unread
	mediaMaxPixels            = 40_000_000
	mediaMinDim               = 64
	mediaMaxDim               = 2048
	mediaMinBytes             = 8192
	mediaMaxBytes             = 700_000
	// mediaFloorSide is the smallest side the shrinking loop tries before giving up.
	mediaFloorSide = 16
)

var mediaQualities = []int{85, 75, 65, 55, 45, 35, 25}

var (
	errMediaTooLarge   = errors.New("media too large")
	errMediaCantResize = errors.New("media can't be resized")
)

// serveMedia answers GET (and HEAD) /v1/media/{hash}.
func (s *Server) serveMedia(w http.ResponseWriter, r *http.Request) {
	started := time.Now()
	outcome := "ok"
	defer func() {
		if rec := recover(); rec != nil {
			outcome = "panic"
			restError(w, http.StatusInternalServerError, "Vitruvian Courier couldn't do that (an internal error).")
		}
		ev := s.log.Info()
		if outcome == "panic" {
			ev = s.log.Warn()
		}
		ev.Str("endpoint", "media").Dur("took", time.Since(started)).Str("outcome", outcome).Msg("rest call")
	}()
	fail := func(status int, why, msg string) {
		outcome = why
		restError(w, status, msg)
	}
	if r.Method != http.MethodGet && r.Method != http.MethodHead {
		w.Header().Set("Allow", "GET, HEAD")
		fail(http.StatusMethodNotAllowed, "method", "Only GET is served here.")
		return
	}
	hash := r.PathValue("hash")
	if _, err := (&media.Store{}).Path(hash); err != nil { // checks the name only
		fail(http.StatusBadRequest, "bad_hash", "That is not a media ID.")
		return
	}
	maxDim, err := mediaParam(r, "maxDim", mediaMinDim, mediaMaxDim)
	if err != nil {
		fail(http.StatusBadRequest, "bad_param", err.Error())
		return
	}
	maxBytes, err := mediaParam(r, "maxBytes", mediaMinBytes, mediaMaxBytes)
	if err != nil {
		fail(http.StatusBadRequest, "bad_param", err.Error())
		return
	}
	blobs := s.media.Load()
	if blobs == nil {
		fail(http.StatusNotFound, "no_store", "No media with that ID.")
		return
	}
	path, err := blobs.Path(hash)
	if err != nil {
		fail(http.StatusBadRequest, "bad_hash", "That is not a media ID.")
		return
	}
	data, err := readCapped(path, mediaMaxSourceBytes)
	switch {
	case errors.Is(err, os.ErrNotExist):
		fail(http.StatusNotFound, "missing", "No media with that ID.")
		return
	case errors.Is(err, errMediaTooLarge):
		fail(http.StatusRequestEntityTooLarge, "too_large", "That file is too large to preview.")
		return
	case err != nil:
		fail(http.StatusInternalServerError, "read", "Vitruvian Courier couldn't read that file.")
		return
	}
	ctype := http.DetectContentType(data)
	switch ctype {
	case "image/png", "image/jpeg", "image/gif", "image/webp":
	default:
		fail(http.StatusUnsupportedMediaType, "not_image", "Only images can be previewed.")
		return
	}
	out, outType, err := resizeImage(data, ctype, maxDim, maxBytes)
	switch {
	case errors.Is(err, errMediaTooLarge):
		fail(http.StatusRequestEntityTooLarge, "too_many_pixels", "That image is too large to preview.")
		return
	case errors.Is(err, errMediaCantResize):
		fail(http.StatusUnprocessableEntity, "cant_resize", "That image can't be made smaller.")
		return
	case err != nil:
		fail(http.StatusUnprocessableEntity, "undecodable", "That image can't be read.")
		return
	}
	h := w.Header()
	h.Set("Content-Type", outType)
	h.Set("X-Content-Type-Options", "nosniff")
	h.Set("Cache-Control", "private, max-age=300")
	h.Set("Content-Length", strconv.Itoa(len(out)))
	_, _ = w.Write(out)
}

// mediaParam reads an optional integer query parameter, clamped to [lo, hi]. 0 means not given.
func mediaParam(r *http.Request, name string, lo, hi int) (int, error) {
	v := r.URL.Query().Get(name)
	if v == "" {
		return 0, nil
	}
	n, err := strconv.Atoi(v)
	if err != nil {
		return 0, errors.New(name + " must be a whole number.")
	}
	return min(max(n, lo), hi), nil
}

// readCapped reads a file, refusing one larger than limit before reading it.
func readCapped(path string, limit int64) ([]byte, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	st, err := f.Stat()
	if err != nil {
		return nil, err
	}
	if !st.Mode().IsRegular() {
		return nil, os.ErrNotExist
	}
	if st.Size() > limit {
		return nil, errMediaTooLarge
	}
	// LimitReader too: the file may have grown since Stat.
	data, err := io.ReadAll(io.LimitReader(f, limit+1))
	if err != nil {
		return nil, err
	}
	if int64(len(data)) > limit {
		return nil, errMediaTooLarge
	}
	return data, nil
}

// resizeImage returns data itself when it already fits maxDim and maxBytes (0 = no limit), or a JPEG no bigger
// than maxBytes.
func resizeImage(data []byte, ctype string, maxDim, maxBytes int) ([]byte, string, error) {
	if maxDim == 0 && maxBytes == 0 {
		return data, ctype, nil
	}
	var w, h int
	if ctype == "image/webp" {
		var ok bool
		if w, h, ok = webpSize(data); !ok {
			return nil, "", errMediaCantResize
		}
	} else {
		cfg, _, err := image.DecodeConfig(bytes.NewReader(data))
		if err != nil {
			return nil, "", err
		}
		w, h = cfg.Width, cfg.Height
	}
	long := max(w, h)
	if (maxDim == 0 || long <= maxDim) && (maxBytes == 0 || len(data) <= maxBytes) {
		return data, ctype, nil
	}
	if ctype == "image/webp" {
		return nil, "", errMediaCantResize // no decoder
	}
	if w <= 0 || h <= 0 || w*h > mediaMaxPixels {
		return nil, "", errMediaTooLarge
	}
	var (
		src image.Image
		err error
	)
	if ctype == "image/gif" {
		src, err = gif.Decode(bytes.NewReader(data)) // the first frame
	} else {
		src, _, err = image.Decode(bytes.NewReader(data))
	}
	if err != nil {
		return nil, "", err
	}
	flat := flatten(src)
	side := long
	if maxDim > 0 {
		side = min(side, maxDim)
	}
	for side >= mediaFloorSide {
		scaled := flat
		if side < long {
			scaled = boxScale(flat, side, long)
		}
		for _, q := range mediaQualities {
			var buf bytes.Buffer
			if err := jpeg.Encode(&buf, scaled, &jpeg.Options{Quality: q}); err != nil {
				return nil, "", err
			}
			if maxBytes == 0 || buf.Len() <= maxBytes {
				return buf.Bytes(), "image/jpeg", nil
			}
		}
		side = side * 3 / 4
	}
	return nil, "", errMediaCantResize
}

// flatten draws img onto opaque white, so transparency survives JPEG as white rather than black.
func flatten(img image.Image) *image.RGBA {
	b := img.Bounds()
	out := image.NewRGBA(image.Rect(0, 0, b.Dx(), b.Dy()))
	draw.Draw(out, out.Bounds(), image.NewUniform(color.White), image.Point{}, draw.Src)
	draw.Draw(out, out.Bounds(), img, b.Min, draw.Over)
	return out
}

// boxScale shrinks src so its longest side (long) becomes side, keeping its shape, by averaging the source pixels
// each new pixel covers: the plain choice for a high-quality shrink, with no new dependency.
func boxScale(src *image.RGBA, side, long int) *image.RGBA {
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	dw, dh := max(1, sw*side/long), max(1, sh*side/long)
	dst := image.NewRGBA(image.Rect(0, 0, dw, dh))
	for y := range dh {
		y0 := y * sh / dh
		y1 := max((y+1)*sh/dh, y0+1)
		for x := range dw {
			x0 := x * sw / dw
			x1 := max((x+1)*sw/dw, x0+1)
			var r, g, b, n uint32
			for yy := y0; yy < y1; yy++ {
				row := src.Pix[yy*src.Stride:]
				for xx := x0; xx < x1; xx++ {
					p := row[xx*4:]
					r += uint32(p[0])
					g += uint32(p[1])
					b += uint32(p[2])
					n++
				}
			}
			o := dst.PixOffset(x, y)
			dst.Pix[o], dst.Pix[o+1], dst.Pix[o+2], dst.Pix[o+3] = uint8(r/n), uint8(g/n), uint8(b/n), 255
		}
	}
	return dst
}

// webpSize reads a WebP's pixel size from its header (lossy, lossless or extended), without decoding it.
func webpSize(d []byte) (w, h int, ok bool) {
	if len(d) < 30 || string(d[0:4]) != "RIFF" || string(d[8:12]) != "WEBP" {
		return 0, 0, false
	}
	switch string(d[12:16]) {
	case "VP8 ":
		if d[23] != 0x9d || d[24] != 0x01 || d[25] != 0x2a {
			return 0, 0, false
		}
		return int(binary.LittleEndian.Uint16(d[26:])) & 0x3fff, int(binary.LittleEndian.Uint16(d[28:])) & 0x3fff, true
	case "VP8L":
		if d[20] != 0x2f {
			return 0, 0, false
		}
		bits := binary.LittleEndian.Uint32(d[21:])
		return int(bits&0x3fff) + 1, int(bits>>14&0x3fff) + 1, true
	case "VP8X":
		return int(uint32(d[24])|uint32(d[25])<<8|uint32(d[26])<<16) + 1, int(uint32(d[27])|uint32(d[28])<<8|uint32(d[29])<<16) + 1, true
	}
	return 0, 0, false
}
