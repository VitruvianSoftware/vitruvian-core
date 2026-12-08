// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package localapi

import (
	"encoding/json"
	"fmt"
	"net/http"
	"time"
)

const (
	// EventsPath serves the authenticated loopback SSE change stream.
	EventsPath = "/v1/events"

	eventsKeepaliveDefault = 25 * time.Second
)

// eventChange is the structural payload carried on each SSE "change" event.
// It deliberately never carries message text, chat titles, sender names, or tokens.
type eventChange struct {
	Kind      string `json:"kind"`
	ChatID    string `json:"chatID,omitempty"`
	MessageID string `json:"messageID,omitempty"`
	Seq       int64  `json:"seq,omitempty"`
}

// SetEventsKeepalive overrides the SSE keepalive interval for new connections, for tests.
func (s *Server) SetEventsKeepalive(d time.Duration) {
	s.mu.Lock()
	s.eventsKeepalive = d
	s.mu.Unlock()
}

func (s *Server) streamConfig() (chan struct{}, time.Duration) {
	s.mu.Lock()
	defer s.mu.Unlock()
	keepalive := s.eventsKeepalive
	if keepalive <= 0 {
		keepalive = eventsKeepaliveDefault
	}
	return s.closing, keepalive
}

func (s *Server) serveEvents(w http.ResponseWriter, r *http.Request) {
	started := time.Now()
	outcome := "ok"
	defer func() {
		s.log.Info().Str("endpoint", "events").Dur("took", time.Since(started)).Str("outcome", outcome).Msg("sse stream")
	}()

	if r.Method != http.MethodGet {
		outcome = "method"
		w.Header().Set("Allow", http.MethodGet)
		restError(w, http.StatusMethodNotAllowed, "Only GET is served here.")
		return
	}
	flusher, ok := w.(http.Flusher)
	if !ok {
		outcome = "unsupported"
		restError(w, http.StatusInternalServerError, "Streaming isn't supported here.")
		return
	}

	// Clear any server write deadline so long-lived SSE connections stay open.
	_ = http.NewResponseController(w).SetWriteDeadline(time.Time{})

	closing, keepaliveInterval := s.streamConfig()
	if closing == nil {
		outcome = "closing"
		restError(w, http.StatusServiceUnavailable, "The local API is shutting down.")
		return
	}

	feed := s.store.Feed()
	defer feed.Close()

	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	w.Header().Set("Connection", "keep-alive")
	w.Header().Set("X-Accel-Buffering", "no")
	w.WriteHeader(http.StatusOK)

	if _, err := fmt.Fprint(w, "event: ready\ndata: {}\n\n"); err != nil {
		outcome = "write_error"
		return
	}
	flusher.Flush()

	ticker := time.NewTicker(keepaliveInterval)
	defer ticker.Stop()

	ctxDone := r.Context().Done()
	for {
		select {
		case <-ctxDone:
			return
		case <-closing:
			return
		case ev, open := <-feed.C:
			if !open {
				return
			}
			payload, err := json.Marshal(eventChange{
				Kind:      ev.Kind,
				ChatID:    ev.RoomID,
				MessageID: ev.EventID,
				Seq:       ev.Seq,
			})
			if err != nil {
				outcome = "marshal_error"
				return
			}
			if _, err := fmt.Fprintf(w, "event: change\ndata: %s\n\n", payload); err != nil {
				outcome = "write_error"
				return
			}
			flusher.Flush()
		case <-ticker.C:
			if _, err := fmt.Fprint(w, ": keepalive\n\n"); err != nil {
				outcome = "write_error"
				return
			}
			flusher.Flush()
		}
	}
}
