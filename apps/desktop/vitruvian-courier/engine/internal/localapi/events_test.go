// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package localapi_test

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"testing"
	"time"

	"github.com/stretchr/testify/require"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/localapi"
)

func (w *world) eventsURL() string {
	return fmt.Sprintf("http://127.0.0.1:%d%s", w.api.Status().Port, localapi.EventsPath)
}

type sseFrame struct {
	event   string
	data    string
	comment string
}

func readSSEFrame(r *bufio.Reader) (sseFrame, error) {
	var f sseFrame
	var sawLine bool
	for {
		line, err := r.ReadString('\n')
		if err != nil {
			return f, err
		}
		line = strings.TrimRight(line, "\r\n")
		if line == "" {
			if sawLine {
				return f, nil
			}
			continue
		}
		sawLine = true
		switch {
		case strings.HasPrefix(line, ":"):
			f.comment = strings.TrimSpace(strings.TrimPrefix(line, ":"))
		case strings.HasPrefix(line, "event:"):
			f.event = strings.TrimSpace(strings.TrimPrefix(line, "event:"))
		case strings.HasPrefix(line, "data:"):
			f.data = strings.TrimSpace(strings.TrimPrefix(line, "data:"))
		}
	}
}

func TestEventsRequiresAuthAndMethod(t *testing.T) {
	w := storeOnly(t)
	_, secret := w.token(t, false)

	resp, err := http.Get(w.eventsURL())
	require.NoError(t, err)
	resp.Body.Close()
	require.Equal(t, http.StatusUnauthorized, resp.StatusCode)

	req, err := http.NewRequest(http.MethodPost, w.eventsURL(), nil)
	require.NoError(t, err)
	req.Header.Set("Authorization", "Bearer "+secret)
	resp, err = http.DefaultClient.Do(req)
	require.NoError(t, err)
	resp.Body.Close()
	require.Equal(t, http.StatusMethodNotAllowed, resp.StatusCode)
	require.Equal(t, http.MethodGet, resp.Header.Get("Allow"))

	req, err = http.NewRequest(http.MethodGet, w.eventsURL(), nil)
	require.NoError(t, err)
	req.Header.Set("Authorization", "Bearer "+secret)
	req.Header.Set("Origin", "https://example.com")
	resp, err = http.DefaultClient.Do(req)
	require.NoError(t, err)
	resp.Body.Close()
	require.Equal(t, http.StatusForbidden, resp.StatusCode)
}

func TestEventsStreamsStructuralChangesAndRedactsContent(t *testing.T) {
	var logs bytes.Buffer
	w := newWorldLogging(t, &logs)
	_, secret := w.token(t, false)

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, w.eventsURL(), nil)
	require.NoError(t, err)
	req.Header.Set("Authorization", "Bearer "+secret)
	resp, err := http.DefaultClient.Do(req)
	require.NoError(t, err)
	defer resp.Body.Close()

	require.Equal(t, http.StatusOK, resp.StatusCode)
	require.Contains(t, resp.Header.Get("Content-Type"), "text/event-stream")

	reader := bufio.NewReader(resp.Body)
	ready, err := readSSEFrame(reader)
	require.NoError(t, err)
	require.Equal(t, "ready", ready.event)
	require.Equal(t, "{}", ready.data)

	secretBody := "top-secret-sse-payload-text"
	w.wa.Incoming(w.waLogin, "chat1", "contact", "sse-msg-1", secretBody)

	deadline := time.After(5 * time.Second)
	var got sseFrame
	var payload map[string]any
	for {
		frameCh := make(chan sseFrame, 1)
		errCh := make(chan error, 1)
		go func() {
			f, err := readSSEFrame(reader)
			if err != nil {
				errCh <- err
				return
			}
			frameCh <- f
		}()
		select {
		case got = <-frameCh:
			if got.event != "change" {
				continue
			}
			require.NotContains(t, got.data, secretBody)
			payload = nil
			require.NoError(t, json.Unmarshal([]byte(got.data), &payload))
			// Wait for the message-level change event (mautrix assigns its own Matrix EventID).
			if msgID, _ := payload["messageID"].(string); msgID != "" {
				goto matched
			}
		case err := <-errCh:
			t.Fatalf("reading change frame: %v", err)
		case <-deadline:
			t.Fatal("timed out waiting for change SSE event")
		}
	}

matched:
	require.NotEmpty(t, payload["kind"])
	require.Equal(t, w.room, payload["chatID"])
	evs, err := w.s.Events(context.Background(), w.room, 1)
	require.NoError(t, err)
	require.Len(t, evs, 1)
	require.Equal(t, evs[0].EventID, payload["messageID"])
	_, hasSeq := payload["seq"]
	require.True(t, hasSeq)

	cancel()
	_, _ = io.ReadAll(resp.Body)
	require.Eventually(t, func() bool {
		return strings.Contains(logs.String(), `"endpoint":"events"`)
	}, 2*time.Second, 10*time.Millisecond)
	require.NotContains(t, logs.String(), secretBody)
	require.NotContains(t, logs.String(), secret)
}

func TestEventsKeepaliveAndShutdownUnblock(t *testing.T) {
	w := storeOnly(t)
	w.api.SetEventsKeepalive(25 * time.Millisecond)
	_, secret := w.token(t, false)

	req, err := http.NewRequest(http.MethodGet, w.eventsURL(), nil)
	require.NoError(t, err)
	req.Header.Set("Authorization", "Bearer "+secret)
	resp, err := http.DefaultClient.Do(req)
	require.NoError(t, err)
	defer resp.Body.Close()

	reader := bufio.NewReader(resp.Body)
	ready, err := readSSEFrame(reader)
	require.NoError(t, err)
	require.Equal(t, "ready", ready.event)

	keepalive, err := readSSEFrame(reader)
	require.NoError(t, err)
	require.Equal(t, "keepalive", keepalive.comment)

	closedDone := make(chan struct{})
	go func() {
		w.api.Close()
		close(closedDone)
	}()

	select {
	case <-closedDone:
	case <-time.After(2 * time.Second):
		t.Fatal("Server.Close blocked on active SSE stream")
	}
}
