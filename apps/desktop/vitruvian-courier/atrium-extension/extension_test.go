// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package main

import (
	"bufio"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
)

type mockCourierServer struct {
	mu           sync.Mutex
	token        string
	canSend      bool
	sseEnabled   bool
	sseFormatMCP bool
	chats        []Chat
	messages     map[string][]Message
	sent         []string
	archived     []bool
	reminders    []float64
	cleared      []string
	focused      []string
	eventsCh     chan ChangeEvent
	sseHits      int
}

func newMockCourier() *mockCourierServer {
	return &mockCourierServer{
		token:      "test-token-123",
		canSend:    true,
		sseEnabled: true,
		eventsCh:   make(chan ChangeEvent, 8),
		chats: []Chat{
			{
				ID:           "chat-1",
				AccountID:    "acct-slack",
				Network:      "slack",
				Title:        "#engineering",
				UnreadCount:  3,
				IsPinned:     true,
				LastActivity: "2026-12-07T18:55:00Z",
			},
			{
				ID:           "chat-2",
				AccountID:    "acct-imessage",
				Network:      "imessage",
				Title:        "Alice",
				UnreadCount:  0,
				LastActivity: "2026-12-07T18:30:00Z",
			},
		},
		messages: map[string][]Message{
			"chat-1": {
				// Newest first, as returned by Courier list_messages.
				{
					ID:         "msg-2",
					ChatID:     "chat-1",
					SenderName: "You",
					IsSender:   true,
					Timestamp:  "2026-12-07T18:55:00Z",
					Text:       "Shipping PR 3 now",
				},
				{
					ID:         "msg-1",
					ChatID:     "chat-1",
					SenderName: "Bob",
					IsSender:   false,
					Timestamp:  "2026-12-07T18:50:00Z",
					Text:       "How is the Atrium extension?",
				},
			},
		},
	}
}

func (m *mockCourierServer) handler() http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/v0/pair":
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(map[string]string{"token": m.token})
			return

		case "/v1/accounts":
			if !m.authorized(r) {
				http.Error(w, "unauthorized", http.StatusUnauthorized)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			_, _ = io.WriteString(w, `[{"accountID":"acct-slack","network":"slack","status":"connected","user":{"id":"u1","isSelf":true,"fullName":"James"}}]`)
			return

		case "/v1/events":
			if !m.authorized(r) {
				http.Error(w, "unauthorized", http.StatusUnauthorized)
				return
			}
			m.mu.Lock()
			sse := m.sseEnabled
			m.sseHits++
			ch := m.eventsCh
			m.mu.Unlock()
			if !sse {
				http.NotFound(w, r)
				return
			}
			w.Header().Set("Content-Type", "text/event-stream")
			w.Header().Set("Cache-Control", "no-cache")
			flusher, _ := w.(http.Flusher)
			_, _ = io.WriteString(w, "event: ready\ndata: {}\n\n")
			if flusher != nil {
				flusher.Flush()
			}
			for {
				select {
				case <-r.Context().Done():
					return
				case ev := <-ch:
					raw, _ := json.Marshal(ev)
					_, _ = io.WriteString(w, "event: change\ndata: "+string(raw)+"\n\n")
					if flusher != nil {
						flusher.Flush()
					}
				}
			}

		case "/v0/mcp":
			if !m.authorized(r) {
				http.Error(w, "unauthorized", http.StatusUnauthorized)
				return
			}
			var req struct {
				ID     any    `json:"id"`
				Method string `json:"method"`
				Params struct {
					Name      string         `json:"name"`
					Arguments map[string]any `json:"arguments"`
				} `json:"params"`
			}
			if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
				http.Error(w, "bad json", http.StatusBadRequest)
				return
			}
			resObj, isErr := m.runTool(req.Params.Name, req.Params.Arguments)
			resBytes, _ := json.Marshal(resObj)
			textPayload := string(resBytes)
			if isErr {
				textPayload, _ = resObj.(string)
			}
			env := map[string]any{
				"jsonrpc": "2.0",
				"id":      req.ID,
				"result": map[string]any{
					"isError": isErr,
					"content": []map[string]any{
						{"type": "text", "text": textPayload},
					},
				},
			}
			raw, _ := json.Marshal(env)
			m.mu.Lock()
			useSSE := m.sseFormatMCP
			m.mu.Unlock()
			if useSSE {
				w.Header().Set("Content-Type", "text/event-stream")
				_, _ = io.WriteString(w, "event: message\ndata: "+string(raw)+"\n\n")
			} else {
				w.Header().Set("Content-Type", "application/json")
				_, _ = w.Write(raw)
			}
			return
		default:
			http.NotFound(w, r)
		}
	})
}

func (m *mockCourierServer) authorized(r *http.Request) bool {
	m.mu.Lock()
	tok := m.token
	m.mu.Unlock()
	return r.Header.Get("Authorization") == "Bearer "+tok
}

func (m *mockCourierServer) runTool(name string, args map[string]any) (any, bool) {
	m.mu.Lock()
	defer m.mu.Unlock()

	switch name {
	case "search_chats":
		out := make([]Chat, 0, len(m.chats))
		unreadOnly, _ := args["unreadOnly"].(bool)
		inbox, _ := args["inbox"].(string)
		q, _ := args["query"].(string)
		for _, c := range m.chats {
			if unreadOnly && c.UnreadCount == 0 {
				continue
			}
			if inbox == "archive" && !c.IsArchived {
				continue
			}
			if q != "" && !strings.Contains(strings.ToLower(c.Title), strings.ToLower(q)) {
				continue
			}
			out = append(out, c)
		}
		return SearchChatsResult{Chats: out}, false

	case "get_chat":
		id, _ := args["chatID"].(string)
		for _, c := range m.chats {
			if c.ID == id {
				return ChatDetail{
					Chat: c,
					Participants: []Participant{
						{ID: "u1", Name: "James", IsSelf: true},
						{ID: "u2", Name: "Bob"},
					},
				}, false
			}
		}
		return "chat not found", true

	case "list_messages":
		id, _ := args["chatID"].(string)
		cursor, _ := args["cursor"].(string)
		if cursor == "cursor-1" {
			return ListMessagesResult{
				Messages: []Message{
					{ID: "msg-0", ChatID: id, SenderName: "Bob", Timestamp: "2026-12-07T18:45:00Z", Text: "Earlier context"},
				},
				HasMore: false,
			}, false
		}
		msgs := append([]Message(nil), m.messages[id]...)
		return ListMessagesResult{
			Messages:     msgs,
			HasMore:      true,
			OldestCursor: "cursor-1",
		}, false

	case "send_message":
		if !m.canSend {
			return "sending is disabled on this token; enable \"Allow sending messages\" in Courier Settings -> Local API", true
		}
		id, _ := args["chatID"].(string)
		text, _ := args["text"].(string)
		m.sent = append(m.sent, id+":"+text)
		newMsg := Message{
			ID:         "msg-new",
			ChatID:     id,
			SenderName: "You",
			IsSender:   true,
			Timestamp:  "2026-12-07T18:59:00Z",
			Text:       text,
		}
		m.messages[id] = append([]Message{newMsg}, m.messages[id]...)
		return map[string]any{"messageID": "msg-new", "chatID": id}, false

	case "archive_chat":
		id, _ := args["chatID"].(string)
		arch, _ := args["archived"].(bool)
		m.archived = append(m.archived, arch)
		for i := range m.chats {
			if m.chats[i].ID == id {
				m.chats[i].IsArchived = arch
			}
		}
		return map[string]any{"chatID": id, "archived": arch}, false

	case "set_chat_reminder":
		rem, _ := args["reminder"].(map[string]any)
		at, _ := rem["remindAtMs"].(float64)
		m.reminders = append(m.reminders, at)
		return map[string]any{"chatID": args["chatID"]}, false

	case "clear_chat_reminder":
		id, _ := args["chatID"].(string)
		m.cleared = append(m.cleared, id)
		return map[string]any{"chatID": id, "cleared": true}, false

	case "focus_app":
		id, _ := args["chatID"].(string)
		m.focused = append(m.focused, id)
		return map[string]any{"focused": true}, false
	}
	return "unknown tool", true
}

type hostHarness struct {
	t       *testing.T
	tool    *toolkit.Tool
	inW     *io.PipeWriter
	outR    *io.PipeReader
	storage map[string]any

	mu       sync.Mutex
	notices  []map[string]any
	respCh   chan map[string]any
	exitCode chan int
	reqID    int
}

func startHarness(t *testing.T, deps Deps, initialStorage map[string]any, features []string) *hostHarness {
	t.Helper()
	inR, inW := io.Pipe()
	outR, outW := io.Pipe()
	if initialStorage == nil {
		initialStorage = map[string]any{}
	}
	tool := NewToolWithIO(deps, inR, outW)
	h := &hostHarness{
		t:        t,
		tool:     tool,
		inW:      inW,
		outR:     outR,
		storage:  initialStorage,
		respCh:   make(chan map[string]any, 32),
		exitCode: make(chan int, 1),
		reqID:    10,
	}

	go func() {
		defer outW.Close()
		h.exitCode <- tool.Serve()
	}()

	// Background pump answers host requests (storage/*, ui/status, ui/badge, notify/*)
	// and forwards responses & notices to the test channels.
	go func() {
		reader := bufio.NewReader(outR)
		for {
			line, err := reader.ReadBytes('\n')
			if err != nil {
				close(h.respCh)
				return
			}
			var msg map[string]any
			if err := json.Unmarshal(line, &msg); err != nil {
				continue
			}
			method, hasMethod := msg["method"].(string)
			id, hasID := msg["id"]
			if hasMethod && hasID && id != nil {
				h.answerHostRequest(id, method, msg["params"])
				continue
			}
			if hasMethod {
				h.mu.Lock()
				h.notices = append(h.notices, msg)
				h.mu.Unlock()
				continue
			}
			h.respCh <- msg
		}
	}()

	hello := map[string]any{
		"jsonrpc": "2.0",
		"id":      "hello",
		"method":  "initialize",
		"params": map[string]any{
			"protocolVersions": []string{"1", "2"},
			"language":         "en",
			"dataFolder":       t.TempDir(),
			"features":         features,
		},
	}
	resp := h.sendRaw(hello)
	if resp["error"] != nil {
		t.Fatalf("initialize error: %v", resp["error"])
	}
	return h
}

func (h *hostHarness) answerHostRequest(id any, method string, rawParams any) {
	params, _ := rawParams.(map[string]any)
	var result any = map[string]any{}
	h.mu.Lock()
	switch method {
	case "storage/get":
		key, _ := params["key"].(string)
		result = map[string]any{"value": h.storage[key]}
	case "storage/set":
		key, _ := params["key"].(string)
		h.storage[key] = params["value"]
	case "ui/status", "ui/badge":
		h.notices = append(h.notices, map[string]any{"method": method, "params": rawParams})
	}
	h.mu.Unlock()
	line, _ := json.Marshal(map[string]any{
		"jsonrpc": "2.0",
		"id":      id,
		"result":  result,
	})
	_, _ = h.inW.Write(append(line, '\n'))
}

func (h *hostHarness) sendRaw(msg map[string]any) map[string]any {
	h.t.Helper()
	line, err := json.Marshal(msg)
	if err != nil {
		h.t.Fatal(err)
	}
	if _, err := h.inW.Write(append(line, '\n')); err != nil {
		h.t.Fatal(err)
	}
	select {
	case resp, ok := <-h.respCh:
		if !ok {
			h.t.Fatal("tool exited unexpectedly")
		}
		return resp
	case <-time.After(5 * time.Second):
		h.t.Fatal("timeout waiting for tool response")
		return nil
	}
}

func (h *hostHarness) call(method string, params any) map[string]any {
	h.reqID++
	return h.sendRaw(map[string]any{
		"jsonrpc": "2.0",
		"id":      h.reqID,
		"method":  method,
		"params":  params,
	})
}

func (h *hostHarness) close() {
	_, _ = h.inW.Write([]byte(`{"jsonrpc":"2.0","method":"shutdown"}` + "\n"))
	_ = h.inW.Close()
	select {
	case code := <-h.exitCode:
		if code != 0 {
			h.t.Errorf("Serve exited with %d", code)
		}
	case <-time.After(5 * time.Second):
		h.t.Error("timeout waiting for Serve exit")
	}
}

func (h *hostHarness) hasNotice(method string) bool {
	h.mu.Lock()
	defer h.mu.Unlock()
	for _, n := range h.notices {
		if n["method"] == method {
			return true
		}
	}
	return false
}

func richFeatures() []string {
	return []string{
		toolkit.FeatureStatus,
		toolkit.FeatureStatusActivity,
		toolkit.FeatureOpenSettings,
		toolkit.FeatureChips,
		toolkit.FeatureSections,
		toolkit.FeatureNotice,
		toolkit.FeatureActions,
		toolkit.FeatureMessages,
		toolkit.FeatureRichRows,
		toolkit.FeatureComposer,
	}
}

func TestPairingRichBlocksAndThreadWorkflow(t *testing.T) {
	mock := newMockCourier()
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()

	h := startHarness(t, Deps{
		BaseURL:      srv.URL,
		PollInterval: 100 * time.Millisecond,
		Debounce:     10 * time.Millisecond,
		Now:          func() time.Time { return time.Date(2026, 12, 7, 19, 0, 0, 0, time.UTC) },
	}, nil, richFeatures())
	defer h.close()

	// 1. Open inbox unpaired -> shows Pair button.
	res := h.call("ui/open", map[string]any{"panel": "inbox"})
	rawTree, _ := json.Marshal(res["result"])
	if !strings.Contains(string(rawTree), `"pair"`) {
		t.Fatalf("expected pair button in unpaired inbox tree: %s", rawTree)
	}

	// 2. Tap pair -> pairs, saves token, loads chats with rich rows.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "pair", "event": "tap"})
	rawTree, _ = json.Marshal(res["result"])
	if !strings.Contains(string(rawTree), "#engineering") || !strings.Contains(string(rawTree), `"emphasis":true`) {
		t.Fatalf("expected rich chat list after pairing: %s", rawTree)
	}

	// 3. Tap chat-1 -> chronological message order (Bob before You), message bubbles & scrollToBottom.
	res = h.call("ui/event", map[string]any{
		"panel": "inbox", "block": "chats", "event": "tap", "value": "chat:chat-1",
	})
	rawTree, _ = json.Marshal(res["result"])
	treeStr := string(rawTree)
	if !strings.Contains(treeStr, `"type":"message"`) || !strings.Contains(treeStr, `"scrollToBottom":true`) {
		t.Fatalf("expected rich message bubbles and scrollToBottom: %s", treeStr)
	}
	bobIdx := strings.Index(treeStr, "How is the Atrium extension?")
	youIdx := strings.Index(treeStr, "Shipping PR 3 now")
	if bobIdx == -1 || youIdx == -1 || bobIdx > youIdx {
		t.Fatalf("expected chronological message order (older Bob before newer You), got: %s", treeStr)
	}

	// 4. Send reply via composer submit.
	res = h.call("ui/event", map[string]any{
		"panel": "inbox", "block": "reply", "event": "submit", "value": "All green!",
	})
	mock.mu.Lock()
	sentCount := len(mock.sent)
	mock.mu.Unlock()
	if sentCount != 1 {
		t.Fatalf("expected 1 sent message, got %d", sentCount)
	}

	// 5. Token without canSend surfaces Courier's error instead of failing silently.
	mock.mu.Lock()
	mock.canSend = false
	mock.mu.Unlock()
	res = h.call("ui/event", map[string]any{
		"panel": "inbox", "block": "reply", "event": "submit", "value": "Blocked",
	})
	rawTree, _ = json.Marshal(res["result"])
	if !strings.Contains(string(rawTree), "sending is disabled on this token") {
		t.Fatalf("expected canSend error banner in thread tree: %s", rawTree)
	}

	// 6. Pop out to thread window + triage actions (archive, snooze, clear, focus).
	res = h.call("ui/event", map[string]any{
		"panel": "inbox", "block": "thread_actions", "event": "tap", "value": "pop_out",
	})
	if res["result"].(map[string]any)["open"] != "thread" {
		t.Fatalf("expected pop_out to open thread window, got %v", res["result"])
	}
	res = h.call("ui/open", map[string]any{"panel": "thread"})
	if res["error"] != nil {
		t.Fatalf("ui/open thread failed: %v", res["error"])
	}
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "archive"})
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "snooze_1h"})
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "clear_reminder"})
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "open_courier"})

	mock.mu.Lock()
	if len(mock.archived) != 1 || !mock.archived[0] || len(mock.reminders) != 1 || len(mock.cleared) != 1 || len(mock.focused) != 1 {
		mock.mu.Unlock()
		t.Fatalf("missing triage RPC calls: archived=%v reminders=%v cleared=%v focused=%v", mock.archived, mock.reminders, mock.cleared, mock.focused)
	}
	mock.mu.Unlock()
}

func TestOldHostFeaturesEmptyEmitsNoGatedBlocks(t *testing.T) {
	mock := newMockCourier()
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()

	h := startHarness(t, Deps{
		BaseURL:      srv.URL,
		PollInterval: time.Hour,
		Debounce:     10 * time.Millisecond,
	}, map[string]any{"token": mock.token}, nil)
	defer h.close()

	for _, panel := range []string{"inbox", "thread", "settings"} {
		res := h.call("ui/open", map[string]any{"panel": panel})
		raw, _ := json.Marshal(res["result"])
		s := string(raw)
		for _, forbidden := range []string{
			`"type":"actions"`, `"type":"message"`, `"type":"chips"`,
			`"scrollToBottom"`, `"submitIcon"`, `"clearOnSubmit"`,
			`"badge"`, `"emphasis"`, `"section"`, `"help"`,
		} {
			if strings.Contains(s, forbidden) {
				t.Fatalf("panel %s emitted gated field %s on old host: %s", panel, forbidden, s)
			}
		}
	}
}

func TestLiveSSEPushUpdatesOpenPanelAndFallsBackOn404(t *testing.T) {
	mock := newMockCourier()
	mock.sseFormatMCP = true
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()

	h := startHarness(t, Deps{
		BaseURL:      srv.URL,
		PollInterval: 50 * time.Millisecond,
		Debounce:     10 * time.Millisecond,
	}, map[string]any{"token": mock.token}, richFeatures())
	defer h.close()

	_ = h.call("ui/open", map[string]any{"panel": "inbox"})

	// Update unread count on mock server and trigger SSE event.
	mock.mu.Lock()
	mock.chats[0].UnreadCount = 9
	mock.mu.Unlock()
	mock.eventsCh <- ChangeEvent{Kind: "message_upsert", ChatID: "chat-1", Seq: 1}

	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		if h.hasNotice("ui/render") && h.hasNotice("ui/status") && h.hasNotice("ui/badge") {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	if !h.hasNotice("ui/render") {
		t.Fatalf("expected SSE change to trigger ui/render on open inbox panel")
	}

	// Polling fallback test on 404 /v1/events.
	pollMock := newMockCourier()
	pollMock.sseEnabled = false
	pollSrv := httptest.NewServer(pollMock.handler())
	defer pollSrv.Close()

	h2 := startHarness(t, Deps{
		BaseURL:      pollSrv.URL,
		PollInterval: 30 * time.Millisecond,
		Debounce:     10 * time.Millisecond,
	}, map[string]any{"token": pollMock.token}, richFeatures())
	defer h2.close()

	_ = h2.call("ui/open", map[string]any{"panel": "inbox"})
	deadline = time.Now().Add(2 * time.Second)
	for time.Now().Before(deadline) {
		if h2.hasNotice("ui/render") {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	if !h2.hasNotice("ui/render") {
		t.Fatalf("expected 404 /v1/events fallback polling to emit ui/render")
	}
}
