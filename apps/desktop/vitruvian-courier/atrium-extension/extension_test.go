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
	"unicode/utf8"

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
	media        map[string]mediaFixture
	mediaQueries []string
}

// mediaFixture is what the mock's GET /v1/media/{hash} answers: a status other than 200, or bytes of a type.
type mediaFixture struct {
	status int
	mime   string
	data   []byte
	// fullData, when set, is served instead of data to a request with no maxBytes (the original).
	fullData []byte
	// shrinkFails answers 422 to a full-size request that asks for shrinking (maxDim=2048); thumbnails are served.
	shrinkFails bool
}

func newMockCourier() *mockCourierServer {
	return &mockCourierServer{
		token:      "test-token-123",
		canSend:    true,
		sseEnabled: true,
		eventsCh:   make(chan ChangeEvent, 8),
		chats: []Chat{
			{
				ID:           "!AbCdEf123:beeper.local",
				AccountID:    "acct-slack",
				Network:      "slack",
				Title:        "#engineering",
				UnreadCount:  3,
				IsPinned:     true,
				LastActivity: "2026-12-07T18:55:00Z",
				Preview:      "You: Shipping PR 3 now",
			},
			{
				ID:           "iMessage;-;+15551234567",
				AccountID:    "acct-imessage",
				Network:      "imessage",
				Title:        "Alice",
				UnreadCount:  0,
				LastActivity: "2026-12-07T18:30:00Z",
				Preview:      "See you at 5",
			},
			{
				ID:           "very-long-" + strings.Repeat("a", 140) + ":matrix.org",
				AccountID:    "acct-signal",
				Network:      "signal",
				Title:        "Security Alerts",
				UnreadCount:  0,
				LastActivity: "2026-12-07T18:00:00Z",
			},
		},
		messages: map[string][]Message{
			"!AbCdEf123:beeper.local": {
				// Newest first, as returned by Courier list_messages.
				{
					ID:         "msg-2",
					ChatID:     "!AbCdEf123:beeper.local",
					SenderName: "You",
					IsSender:   true,
					Timestamp:  "2026-12-07T18:55:00Z",
					Text:       "Shipping PR 3 now",
				},
				{
					ID:         "msg-1",
					ChatID:     "!AbCdEf123:beeper.local",
					SenderName: "Bob",
					IsSender:   false,
					Timestamp:  "2026-12-07T18:50:00Z",
					Text:       "How is the Atrium extension?",
				},
			},
		},
	}
}

func (m *mockCourierServer) serveMedia(w http.ResponseWriter, r *http.Request) {
	if !m.authorized(r) {
		http.Error(w, "unauthorized", http.StatusUnauthorized)
		return
	}
	hash := strings.TrimPrefix(r.URL.Path, "/v1/media/")
	m.mu.Lock()
	m.mediaQueries = append(m.mediaQueries, hash+"?"+r.URL.RawQuery)
	fx, ok := m.media[hash]
	m.mu.Unlock()
	if !ok {
		http.NotFound(w, r)
		return
	}
	if fx.status != 0 && fx.status != http.StatusOK {
		http.Error(w, `{"error":"x"}`, fx.status)
		return
	}
	shrink := r.URL.Query().Get("maxBytes") != ""
	if r.URL.Query().Get("maxDim") == "2048" && fx.shrinkFails {
		http.Error(w, `{"error":"unprocessable"}`, http.StatusUnprocessableEntity)
		return
	}
	data := fx.data
	if !shrink && fx.fullData != nil {
		data = fx.fullData
	}
	w.Header().Set("Content-Type", fx.mime)
	_, _ = w.Write(data)
}

func (m *mockCourierServer) mediaHits(hash string) int {
	m.mu.Lock()
	defer m.mu.Unlock()
	n := 0
	for _, q := range m.mediaQueries {
		if strings.HasPrefix(q, hash+"?") {
			n++
		}
	}
	return n
}

func (m *mockCourierServer) handler() http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if strings.HasPrefix(r.URL.Path, "/v1/media/") {
			m.serveMedia(w, r)
			return
		}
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
	assertValidUITree(t, res["result"].(map[string]any)["tree"])
	rawTree, _ := json.Marshal(res["result"])
	if !strings.Contains(string(rawTree), `"pair"`) {
		t.Fatalf("expected pair button in unpaired inbox tree: %s", rawTree)
	}

	// 2. Tap pair -> pairs, saves token, loads chats with rich rows.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "pair", "event": "tap"})
	assertValidUITree(t, res["result"].(map[string]any)["tree"])
	rawTree, _ = json.Marshal(res["result"])
	if !strings.Contains(string(rawTree), "#engineering") || !strings.Contains(string(rawTree), `"emphasis":true`) {
		t.Fatalf("expected rich chat list after pairing: %s", rawTree)
	}

	// 3. Tap chat row -> chronological message order (Bob before You), message bubbles & scrollToBottom.
	const targetChatID = "!AbCdEf123:beeper.local"
	res = h.call("ui/event", map[string]any{
		"panel": "inbox", "block": "chats", "event": "tap", "value": chatRowID(targetChatID),
	})
	inlineTree := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, inlineTree)
	assertThreadActionsNearComposer(t, inlineTree, "thread_actions")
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
	assertValidUITree(t, res["result"].(map[string]any)["tree"])
	mock.mu.Lock()
	sentCount := len(mock.sent)
	var firstSent string
	if sentCount > 0 {
		firstSent = mock.sent[0]
	}
	mock.mu.Unlock()
	if sentCount != 1 || firstSent != targetChatID+":All green!" {
		t.Fatalf("expected sent message for %s, got count=%d first=%q", targetChatID, sentCount, firstSent)
	}

	// 5. Token without canSend surfaces Courier's error instead of failing silently.
	mock.mu.Lock()
	mock.canSend = false
	mock.mu.Unlock()
	res = h.call("ui/event", map[string]any{
		"panel": "inbox", "block": "reply", "event": "submit", "value": "Blocked",
	})
	assertValidUITree(t, res["result"].(map[string]any)["tree"])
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
	windowTree := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, windowTree)
	assertThreadActionsNearComposer(t, windowTree, "window_actions")
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "archive"})
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "snooze_1h"})
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "clear_reminder"})
	_ = h.call("ui/event", map[string]any{"panel": "thread", "block": "window_actions", "event": "tap", "value": "open_courier"})

	mock.mu.Lock()
	if len(mock.archived) != 1 || !mock.archived[0] || len(mock.reminders) != 1 || len(mock.cleared) != 1 || mock.cleared[0] != targetChatID || len(mock.focused) != 1 || mock.focused[0] != targetChatID {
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
		assertValidUITree(t, res["result"].(map[string]any)["tree"])
		raw, _ := json.Marshal(res["result"])
		s := string(raw)
		for _, forbidden := range []string{
			`"type":"actions"`, `"type":"message"`, `"type":"chips"`,
			`"scrollToBottom"`, `"submitIcon"`, `"clearOnSubmit"`,
			`"badge"`, `"emphasis"`, `"section"`, `"help"`,
			`"header"`, `"footer"`, `"markdown"`,
		} {
			if strings.Contains(s, forbidden) {
				t.Fatalf("panel %s emitted gated field %s on old host: %s", panel, forbidden, s)
			}
		}
	}

	// Tap fallback filter button "filter_unread" -> filters out read chats and stays protocol-valid.
	res := h.call("ui/event", map[string]any{"panel": "inbox", "block": "filter_unread", "event": "tap"})
	tree := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, tree)
	raw, _ := json.Marshal(tree)
	if !strings.Contains(string(raw), "#engineering") || strings.Contains(string(raw), "Alice") {
		t.Fatalf("expected filter_unread to keep #engineering and exclude Alice: %s", raw)
	}
}

func TestProtocolValidatorRejectsMalformedIDs(t *testing.T) {
	malformed := []string{
		"",
		"chat:chat-1",
		"filter:all",
		"chat:!AbC:beeper.local",
		".leading",
		"trailing.",
		"a..b",
		strings.Repeat("a", 129),
	}
	for _, id := range malformed {
		if isWellFormedProtocolName(id) {
			t.Errorf("expected malformed id %q to be rejected", id)
		}
	}
	valid := []string{
		chatRowID("!AbCdEf123:beeper.local"),
		chatRowID("iMessage;-;+15551234567"),
		chatRowID(strings.Repeat("x", 200)),
		"filter_all",
		"filter_unread",
	}
	for _, id := range valid {
		if !isWellFormedProtocolName(id) {
			t.Errorf("expected id %q to satisfy protocol name rules", id)
		}
	}
}

func assertThreadActionsNearComposer(t *testing.T, treeObj any, actionsID string) {
	t.Helper()
	tree := treeObj.(map[string]any)
	blocks := tree["blocks"].([]any)
	lastMsgIdx, actionsIdx, replyIdx := -1, -1, -1
	for i, rawBlock := range blocks {
		block := rawBlock.(map[string]any)
		typ, _ := block["type"].(string)
		id, _ := block["id"].(string)
		if typ == "message" {
			lastMsgIdx = i
		}
		if typ == "actions" && id == actionsID {
			actionsIdx = i
		}
		if id == "reply" {
			replyIdx = i
		}
	}
	if lastMsgIdx == -1 || actionsIdx == -1 || replyIdx == -1 {
		t.Fatalf("expected message (%d), actions %q (%d), and reply (%d) blocks", lastMsgIdx, actionsID, actionsIdx, replyIdx)
	}
	if !(lastMsgIdx < actionsIdx && actionsIdx < replyIdx) {
		t.Fatalf("expected actions %q (%d) after last message (%d) and before reply composer (%d)", actionsID, actionsIdx, lastMsgIdx, replyIdx)
	}
}

func isWellFormedProtocolName(s string) bool {
	if s == "" || len(s) > 128 || strings.HasPrefix(s, ".") || strings.HasSuffix(s, ".") || strings.Contains(s, "..") {
		return false
	}
	for i := 0; i < len(s); i++ {
		c := s[i]
		isValid := (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == '_'
		if !isValid {
			return false
		}
	}
	return true
}

func assertValidUITree(t *testing.T, treeObj any) {
	t.Helper()
	raw, err := json.Marshal(treeObj)
	if err != nil {
		t.Fatalf("marshal tree: %v", err)
	}
	if len(raw) > 262144 {
		t.Fatalf("tree exceeds 262144 bytes: %d", len(raw))
	}
	tree, ok := treeObj.(map[string]any)
	if !ok {
		t.Fatalf("expected tree object, got %T", treeObj)
	}
	blocks, ok := tree["blocks"].([]any)
	if !ok {
		t.Fatalf("expected blocks array, got %T", tree["blocks"])
	}
	// header and footer are optional, but when present they are non-empty block arrays, and header, blocks and
	// footer together hold at most 200 blocks.
	all := append([]any(nil), blocks...)
	for _, key := range []string{"header", "footer"} {
		raw, present := tree[key]
		if !present {
			continue
		}
		bars, ok := raw.([]any)
		if !ok || len(bars) == 0 {
			t.Fatalf("%s must be left out or a non-empty array, got %#v", key, raw)
		}
		all = append(all, bars...)
	}
	if len(all) > 200 {
		t.Fatalf("too many blocks (header+blocks+footer): %d", len(all))
	}
	needsID := map[string]bool{
		"button": true, "toggle": true, "field": true, "list": true, "choice": true, "chips": true, "actions": true,
	}
	seenBlockIDs := make(map[string]bool, len(all))
	for bi, rawBlock := range all {
		block, ok := rawBlock.(map[string]any)
		if !ok {
			t.Fatalf("blocks[%d] not object: %T", bi, rawBlock)
		}
		typ, _ := block["type"].(string)
		idVal, hasID := block["id"].(string)
		if needsID[typ] && (!hasID || idVal == "") {
			t.Fatalf("blocks[%d] (%s) missing required id", bi, typ)
		}
		if hasID && !isWellFormedProtocolName(idVal) {
			t.Fatalf("blocks[%d].id is not well formed: %q", bi, idVal)
		}
		if hasID {
			if seenBlockIDs[idVal] {
				t.Fatalf("blocks[%d].id duplicate across header/blocks/footer: %q", bi, idVal)
			}
			seenBlockIDs[idVal] = true
		}
		switch typ {
		case "list":
			rows, ok := block["rows"].([]any)
			if !ok || len(rows) > 200 {
				t.Fatalf("blocks[%d].rows invalid: ok=%v len=%d", bi, ok, len(rows))
			}
			seenRows := make(map[string]bool, len(rows))
			for ri, rawRow := range rows {
				row, ok := rawRow.(map[string]any)
				if !ok {
					t.Fatalf("blocks[%d].rows[%d] not object", bi, ri)
				}
				rid, _ := row["id"].(string)
				if !isWellFormedProtocolName(rid) {
					t.Fatalf("blocks[%d].rows[%d].id is not well formed: %q", bi, ri, rid)
				}
				if seenRows[rid] {
					t.Fatalf("blocks[%d].rows[%d].id duplicate: %q", bi, ri, rid)
				}
				seenRows[rid] = true
			}
		case "actions":
			items, ok := block["items"].([]any)
			if !ok || len(items) < 1 || len(items) > 8 {
				t.Fatalf("blocks[%d].items invalid count", bi)
			}
			seenItems := make(map[string]bool, len(items))
			for ii, rawItem := range items {
				item, ok := rawItem.(map[string]any)
				if !ok {
					t.Fatalf("blocks[%d].items[%d] not object", bi, ii)
				}
				iid, _ := item["id"].(string)
				if !isWellFormedProtocolName(iid) {
					t.Fatalf("blocks[%d].items[%d].id is not well formed: %q", bi, ii, iid)
				}
				if seenItems[iid] {
					t.Fatalf("blocks[%d].items[%d].id duplicate: %q", bi, ii, iid)
				}
				seenItems[iid] = true
			}
		case "chips", "choice":
			opts, ok := block["options"].([]any)
			if !ok || len(opts) < 1 || len(opts) > 64 {
				t.Fatalf("blocks[%d].options invalid count", bi)
			}
			seenVals := make(map[string]bool, len(opts))
			for oi, rawOpt := range opts {
				opt, _ := rawOpt.(map[string]any)
				val, _ := opt["value"].(string)
				if utf8.RuneCountInString(val) > 128 || seenVals[val] {
					t.Fatalf("blocks[%d].options[%d].value invalid: %q", bi, oi, val)
				}
				seenVals[val] = true
			}
		case "message":
			if _, ok := block["text"].(string); !ok {
				t.Fatalf("blocks[%d] message must carry a text string (it may be empty): %v", bi, block)
			}
			if img, has := block["image"]; has {
				uri, _ := img.(string)
				if !strings.HasPrefix(uri, "data:image/") || !strings.Contains(uri, ";base64,") || len(uri) <= len("data:image/png;base64,") {
					t.Fatalf("blocks[%d].image is not a non-empty image data address", bi)
				}
				if !hasID || !strings.HasPrefix(idVal, "img_") {
					t.Fatalf("blocks[%d] with an image must carry an img_ id, got %q", bi, idVal)
				}
			}
		case "text":
			if linesVal, ok := block["lines"].(float64); ok && (linesVal < 1 || linesVal > 10) {
				t.Fatalf("blocks[%d].lines out of range: %v", bi, linesVal)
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
	mock.eventsCh <- ChangeEvent{Kind: "message_upsert", ChatID: "!AbCdEf123:beeper.local", Seq: 1}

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

func pinnedFeatures() []string {
	return append(richFeatures(), toolkit.FeaturePinnedBars, toolkit.FeatureMessageMarkdown)
}

// treeBlocks is the blocks of one part of a tree ("header", "blocks" or "footer"), nil when it has none.
func treeBlocks(treeObj any, part string) []map[string]any {
	tree, _ := treeObj.(map[string]any)
	raw, _ := tree[part].([]any)
	out := make([]map[string]any, 0, len(raw))
	for _, b := range raw {
		if m, ok := b.(map[string]any); ok {
			out = append(out, m)
		}
	}
	return out
}

func findBlock(blocks []map[string]any, id string) map[string]any {
	for _, b := range blocks {
		if b["id"] == id {
			return b
		}
	}
	return nil
}

func hasBlockType(blocks []map[string]any, typ string) bool {
	for _, b := range blocks {
		if b["type"] == typ {
			return true
		}
	}
	return false
}

func actionIDs(block map[string]any) []string {
	var ids []string
	items, _ := block["items"].([]any)
	for _, raw := range items {
		item, _ := raw.(map[string]any)
		id, _ := item["id"].(string)
		ids = append(ids, id)
	}
	return ids
}

func containsString(list []string, want string) bool {
	for _, s := range list {
		if s == want {
			return true
		}
	}
	return false
}

func TestPinnedBarsInboxAndThread(t *testing.T) {
	mock := newMockCourier()
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()

	h := startHarness(t, Deps{
		BaseURL:      srv.URL,
		PollInterval: time.Hour,
		Debounce:     10 * time.Millisecond,
		Now:          func() time.Time { return time.Date(2026, 12, 7, 19, 0, 0, 0, time.UTC) },
	}, map[string]any{"token": mock.token}, pinnedFeatures())
	defer h.close()

	// Inbox: chips and search are pinned on top, rows carry previews, and a connected inbox has no footer.
	res := h.call("ui/open", map[string]any{"panel": "inbox"})
	inbox := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, inbox)
	header := treeBlocks(inbox, "header")
	if findBlock(header, "filter") == nil || findBlock(header, "search") == nil {
		t.Fatalf("expected filter chips and search field in the pinned header: %v", header)
	}
	body := treeBlocks(inbox, "blocks")
	if findBlock(body, "filter") != nil || findBlock(body, "search") != nil {
		t.Fatalf("chips and search must not also scroll with the chats: %v", body)
	}
	list := findBlock(body, "chats")
	if list == nil {
		t.Fatalf("expected chat list in blocks: %v", body)
	}
	rows, _ := list["rows"].([]any)
	if len(rows) != 3 {
		t.Fatalf("expected 3 chat rows, got %d", len(rows))
	}
	first, _ := rows[0].(map[string]any)
	if first["subtitle"] != "Pinned · You: Shipping PR 3 now" || first["badge"] != "3" || first["emphasis"] != true || first["trailing"] != "5m" {
		t.Fatalf("expected pinned preview row with unread badge, emphasis and relative time, got %v", first)
	}
	third, _ := rows[2].(map[string]any)
	if third["subtitle"] != "Signal" {
		t.Fatalf("a chat with no preview keeps its network subtitle, got %v", third["subtitle"])
	}
	if f := treeBlocks(inbox, "footer"); len(f) != 0 {
		t.Fatalf("a connected inbox needs no footer: %v", f)
	}

	// No chats match: the footer offers the way out.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "search", "event": "submit", "value": "zzz"})
	empty := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, empty)
	if findBlock(treeBlocks(empty, "footer"), "inbox_actions") == nil {
		t.Fatalf("expected refresh/open actions in the footer of an empty inbox: %v", treeBlocks(empty, "footer"))
	}
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "search", "event": "submit", "value": ""})
	assertValidUITree(t, res["result"].(map[string]any)["tree"])

	// Thread: triage bar and title pinned on top, messages in the middle, composer pinned below.
	const targetChatID = "!AbCdEf123:beeper.local"
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "chats", "event": "tap", "value": chatRowID(targetChatID)})
	thread := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, thread)
	header = treeBlocks(thread, "header")
	bar := findBlock(header, "thread_actions")
	if bar == nil {
		t.Fatalf("expected thread_actions in the pinned header: %v", header)
	}
	for _, want := range []string{"back", "archive", "refresh", "open_courier"} {
		if !containsString(actionIDs(bar), want) {
			t.Fatalf("expected %q in the header action bar, got %v", want, actionIDs(bar))
		}
	}
	if !hasBlockType(header, "row") {
		t.Fatalf("expected a title row in the header: %v", header)
	}
	rawHeader, _ := json.Marshal(header)
	if !strings.Contains(string(rawHeader), "#engineering") || !strings.Contains(string(rawHeader), "Slack") {
		t.Fatalf("expected title and network in the header: %s", rawHeader)
	}
	body = treeBlocks(thread, "blocks")
	if findBlock(body, "reply") != nil || findBlock(body, "thread_actions") != nil {
		t.Fatalf("composer and actions are pinned, not scrolling: %v", body)
	}
	if findBlock(body, "load_earlier") == nil || body[0]["id"] != "load_earlier" {
		t.Fatalf("expected Load older messages first when there is more history: %v", body)
	}
	if body[0]["title"] != "Load older messages" {
		t.Fatalf("unexpected load button title: %v", body[0]["title"])
	}
	var bubbles int
	for _, b := range body {
		if b["type"] != "message" {
			continue
		}
		bubbles++
		if b["markdown"] != true {
			t.Fatalf("message bubbles are Markdown when the host supports it: %v", b)
		}
	}
	if bubbles != 2 {
		t.Fatalf("expected 2 message bubbles, got %d", bubbles)
	}
	if tree := thread.(map[string]any); tree["scrollToBottom"] != true {
		t.Fatalf("expected scrollToBottom on the thread: %v", tree)
	}
	footer := treeBlocks(thread, "footer")
	if findBlock(footer, "reply") == nil || len(footer) != 1 {
		t.Fatalf("expected just the composer in the footer: %v", footer)
	}

	// An error shows above the composer in the footer.
	mock.mu.Lock()
	mock.canSend = false
	mock.mu.Unlock()
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "reply", "event": "submit", "value": "Blocked"})
	failed := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, failed)
	footer = treeBlocks(failed, "footer")
	if len(footer) != 2 || footer[0]["type"] != "text" || !strings.Contains(footer[0]["text"].(string), "sending is disabled") || footer[1]["id"] != "reply" {
		t.Fatalf("expected error banner then composer in the footer: %v", footer)
	}

	// Load older messages keeps the pinned layout and puts the older message first.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "load_earlier", "event": "tap"})
	older := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, older)
	rawOlder, _ := json.Marshal(older)
	if !strings.Contains(string(rawOlder), "Earlier context") || strings.Contains(string(rawOlder), "Load older messages") {
		t.Fatalf("expected the earlier message and no more load button: %s", rawOlder)
	}

	// Pop-out window.
	res = h.call("ui/open", map[string]any{"panel": "thread"})
	window := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, window)
	if findBlock(treeBlocks(window, "header"), "window_actions") == nil || findBlock(treeBlocks(window, "footer"), "reply") == nil {
		t.Fatalf("expected the window thread to pin its actions and composer: %v", window)
	}

	// Back returns to the inbox layout.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "thread_actions", "event": "tap", "value": "back"})
	back := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, back)
	if findBlock(treeBlocks(back, "header"), "search") == nil {
		t.Fatalf("expected the inbox header after Back: %v", back)
	}
}

func TestPinnedBarsFooterReportsOfflineAndErrors(t *testing.T) {
	mock := newMockCourier()
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()

	// A token the Courier refuses leaves the inbox disconnected, so the footer says so and offers a way out.
	h := startHarness(t, Deps{
		BaseURL:      srv.URL,
		PollInterval: time.Hour,
		Debounce:     10 * time.Millisecond,
	}, map[string]any{"token": "stale-token"}, pinnedFeatures())
	defer h.close()

	res := h.call("ui/open", map[string]any{"panel": "inbox"})
	tree := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, tree)
	footer := treeBlocks(tree, "footer")
	if len(footer) < 2 || footer[0]["type"] != "text" || findBlock(footer, "inbox_actions") == nil {
		t.Fatalf("expected a status line and the refresh/open bar in the footer: %v", footer)
	}
	if findBlock(treeBlocks(tree, "header"), "search") == nil {
		t.Fatalf("the header stays pinned while disconnected: %v", tree)
	}
}

// Pinned bars without message Markdown (and the reverse) each degrade on their own.
func TestPinnedBarsAndMarkdownAreGatedIndependently(t *testing.T) {
	const targetChatID = "!AbCdEf123:beeper.local"
	for name, tc := range map[string]struct {
		features     []string
		wantPinned   bool
		wantMarkdown bool
	}{
		"bars only":     {append(richFeatures(), toolkit.FeaturePinnedBars), true, false},
		"markdown only": {append(richFeatures(), toolkit.FeatureMessageMarkdown), false, true},
		"legacy":        {richFeatures(), false, false},
	} {
		t.Run(name, func(t *testing.T) {
			mock := newMockCourier()
			srv := httptest.NewServer(mock.handler())
			defer srv.Close()
			h := startHarness(t, Deps{BaseURL: srv.URL, PollInterval: time.Hour, Debounce: 10 * time.Millisecond},
				map[string]any{"token": mock.token}, tc.features)
			defer h.close()

			inbox := h.call("ui/open", map[string]any{"panel": "inbox"})["result"].(map[string]any)["tree"]
			assertValidUITree(t, inbox)
			if got := len(treeBlocks(inbox, "header")) > 0; got != tc.wantPinned {
				t.Fatalf("inbox header present=%v, want %v", got, tc.wantPinned)
			}
			if !tc.wantPinned {
				// The flat layout keeps everything in blocks, in the old order.
				if findBlock(treeBlocks(inbox, "blocks"), "search") == nil || findBlock(treeBlocks(inbox, "blocks"), "filter") == nil {
					t.Fatalf("flat inbox must carry the chips and search in blocks: %v", inbox)
				}
			}
			thread := h.call("ui/event", map[string]any{"panel": "inbox", "block": "chats", "event": "tap", "value": chatRowID(targetChatID)})["result"].(map[string]any)["tree"]
			assertValidUITree(t, thread)
			if got := len(treeBlocks(thread, "header")) > 0 && len(treeBlocks(thread, "footer")) > 0; got != tc.wantPinned {
				t.Fatalf("thread header+footer present=%v, want %v", got, tc.wantPinned)
			}
			if !tc.wantPinned {
				assertThreadActionsNearComposer(t, thread, "thread_actions")
			}
			rawThread, _ := json.Marshal(thread)
			if got := strings.Contains(string(rawThread), `"markdown":true`); got != tc.wantMarkdown {
				t.Fatalf("markdown present=%v, want %v: %s", got, tc.wantMarkdown, rawThread)
			}
		})
	}
}

func TestPinnedThreadStaysWithinBlockLimit(t *testing.T) {
	mock := newMockCourier()
	const targetChatID = "!AbCdEf123:beeper.local"
	msgs := make([]Message, 0, 400)
	for i := 0; i < 400; i++ { // newest first, as Courier returns them
		msgs = append(msgs, Message{ID: "m" + strings.Repeat("x", i%3), ChatID: targetChatID, SenderName: "Bob", Timestamp: "2026-12-07T18:50:00Z", Text: "hello"})
	}
	mock.messages[targetChatID] = msgs
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()
	h := startHarness(t, Deps{BaseURL: srv.URL, PollInterval: time.Hour, Debounce: 10 * time.Millisecond},
		map[string]any{"token": mock.token}, pinnedFeatures())
	defer h.close()

	_ = h.call("ui/open", map[string]any{"panel": "inbox"})
	thread := h.call("ui/event", map[string]any{"panel": "inbox", "block": "chats", "event": "tap", "value": chatRowID(targetChatID)})["result"].(map[string]any)["tree"]
	assertValidUITree(t, thread)
	window := h.call("ui/open", map[string]any{"panel": "thread"})["result"].(map[string]any)["tree"]
	assertValidUITree(t, window)
	if n := len(treeBlocks(window, "blocks")); n < 100 {
		t.Fatalf("expected the window to show a long history, got %d blocks", n)
	}
}

func imageFeatures() []string {
	return append(richFeatures(), toolkit.FeatureImagePreview)
}

func fakeImage(n int) []byte {
	b := make([]byte, n)
	for i := range b {
		b[i] = byte(i*7 + 3)
	}
	return b
}

// imageHarness opens the thread of the mock's first chat and returns the thread tree's blocks.
func openImageThread(t *testing.T, h *hostHarness) map[string]any {
	t.Helper()
	_ = h.call("ui/open", map[string]any{"panel": "inbox"})
	res := h.call("ui/event", map[string]any{"panel": "inbox", "block": "chats", "event": "tap", "value": chatRowID("!AbCdEf123:beeper.local")})
	tree := res["result"].(map[string]any)["tree"]
	assertValidUITree(t, tree)
	return tree.(map[string]any)
}

func messageBlockAt(t *testing.T, tree map[string]any, text string) map[string]any {
	t.Helper()
	for _, raw := range treeBlocks(tree, "blocks") {
		b := raw
		if b["type"] == "message" && b["text"] == text {
			return b
		}
	}
	t.Fatalf("no message block with text %q in %v", text, tree)
	return nil
}

func imageMessages() []Message {
	return []Message{ // newest first, as Courier returns them
		{
			ID: "m-doc", ChatID: "!AbCdEf123:beeper.local", SenderName: "Bob", Timestamp: "2026-12-07T18:58:00Z",
			Attachments: []Attachment{{ID: "h-doc", Type: "file", FileName: "notes.pdf", MimeType: "application/pdf"}},
		},
		{
			ID: "m-cap", ChatID: "!AbCdEf123:beeper.local", SenderName: "Bob", Timestamp: "2026-12-07T18:57:00Z", Text: "Look at this",
			Attachments: []Attachment{{ID: "h-cap", Type: "image", FileName: "cap.png", MimeType: "image/png"}},
		},
		{
			ID: "m-img", ChatID: "!AbCdEf123:beeper.local", SenderName: "Bob", Timestamp: "2026-12-07T18:56:00Z",
			Attachments: []Attachment{{ID: "h-img", Type: "image", FileName: "image.png", MimeType: "image/png"}},
		},
	}
}

func TestInlineThumbnailsRenderCacheAndFallBack(t *testing.T) {
	mock := newMockCourier()
	const chat = "!AbCdEf123:beeper.local"
	msgs := imageMessages()
	msgs = append([]Message{
		{
			ID: "m-multi", ChatID: chat, SenderName: "Bob", Timestamp: "2026-12-07T18:59:00Z",
			Attachments: []Attachment{
				{ID: "h-img", Type: "image", FileName: "image.png"},
				{ID: "h-pdf", Type: "file", FileName: "extra.pdf"},
			},
		},
		{
			ID: "m-noid", ChatID: chat, SenderName: "Bob", Timestamp: "2026-12-07T19:00:00Z",
			Attachments: []Attachment{{Type: "image", FileName: "old.png"}},
		},
		{
			ID: "m-video", ChatID: chat, SenderName: "Bob", Timestamp: "2026-12-07T19:01:00Z",
			Attachments: []Attachment{{ID: "h-vid", Type: "video", FileName: "clip.mp4"}},
		},
		{
			ID: "m-broken", ChatID: chat, SenderName: "Bob", Timestamp: "2026-12-07T19:02:00Z",
			Attachments: []Attachment{{ID: "h-broken", Type: "sticker", FileName: "broken.webp"}},
		},
	}, msgs...)
	mock.messages[chat] = msgs
	mock.media = map[string]mediaFixture{
		"h-img":    {mime: "image/png", data: fakeImage(3000)},
		"h-cap":    {mime: "image/png", data: fakeImage(2000)},
		"h-broken": {status: http.StatusInternalServerError},
	}
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()
	h := startHarness(t, Deps{BaseURL: srv.URL, PollInterval: time.Hour, Debounce: 10 * time.Millisecond},
		map[string]any{"token": mock.token}, imageFeatures())
	defer h.close()

	tree := openImageThread(t, h)

	// Captionless picture: drawn inline, the "[Attachment: image.png]" placeholder is gone, the text is empty.
	var pic map[string]any
	for _, raw := range treeBlocks(tree, "blocks") {
		b := raw
		if b["image"] != nil && b["text"] == "" && b["id"] == imageBlockID("m-img", "h-img") {
			pic = b
		}
	}
	if pic == nil {
		raw, _ := json.Marshal(tree)
		t.Fatalf("expected an inline captionless picture for m-img: %s", raw)
	}
	if pic["imageAlt"] != "image.png" || !strings.HasPrefix(pic["image"].(string), "data:image/png;base64,") {
		t.Fatalf("unexpected picture block: %v", pic)
	}
	for _, b := range treeBlocks(tree, "blocks") {
		if b["type"] == "message" && b["text"] == "[Attachment: image.png]" {
			t.Fatalf("redundant placeholder text for a message that shows its picture: %v", b["id"])
		}
	}

	// Caption and picture together.
	cap := messageBlockAt(t, tree, "Look at this")
	if cap["image"] == nil || cap["id"] != imageBlockID("m-cap", "h-cap") {
		t.Fatalf("caption message must also carry its picture: %v", cap)
	}

	// Picture plus a document: the picture inline, the document listed.
	multi := messageBlockAt(t, tree, "[Attachment: extra.pdf]")
	if multi["image"] == nil {
		t.Fatalf("expected inline picture on the multi-attachment message: %v", multi)
	}

	// Fallbacks: non-image, no id, failed thumbnail, document.
	for _, text := range []string{"[Attachment: clip.mp4]", "[Attachment: old.png]", "[Attachment: broken.webp]", "[Attachment: notes.pdf]"} {
		b := messageBlockAt(t, tree, text)
		if b["image"] != nil || b["id"] != nil {
			t.Fatalf("%s must fall back to text without a picture: %v", text, b)
		}
	}

	// Thumbnails are small and asked for with the compact limits, once each.
	mock.mu.Lock()
	queries := append([]string(nil), mock.mediaQueries...)
	mock.mu.Unlock()
	for _, q := range queries {
		if !strings.HasSuffix(q, "?maxBytes=24000&maxDim=400") {
			t.Fatalf("thumbnail request without the compact limits: %q", q)
		}
	}

	// A re-render (refresh) is served from the cache: no new fetch for pictures that worked.
	before := mock.mediaHits("h-img") + mock.mediaHits("h-cap")
	_ = h.call("ui/event", map[string]any{"panel": "inbox", "block": "thread_actions", "event": "tap", "value": "refresh"})
	_ = h.call("ui/open", map[string]any{"panel": "thread"})
	if after := mock.mediaHits("h-img") + mock.mediaHits("h-cap"); after != before {
		t.Fatalf("re-render refetched cached thumbnails: before=%d after=%d", before, after)
	}
	if before != 2 {
		t.Fatalf("expected exactly one thumbnail fetch per picture, got %d", before)
	}
}

func TestInlineThumbnailsHonourPageBudgetNewestFirst(t *testing.T) {
	mock := newMockCourier()
	const chat = "!AbCdEf123:beeper.local"
	mock.media = map[string]mediaFixture{}
	var msgs []Message
	for i := 0; i < 12; i++ { // newest first
		hash := "h" + strings.Repeat("a", i)
		id := "m" + strings.Repeat("b", i)
		mock.media[hash] = mediaFixture{mime: "image/jpeg", data: fakeImage(24000)}
		msgs = append(msgs, Message{
			ID: id, ChatID: chat, SenderName: "Bob", Timestamp: "2026-12-07T18:50:00Z",
			Attachments: []Attachment{{ID: hash, Type: "image", FileName: "p" + strings.Repeat("x", i) + ".jpg"}},
		})
	}
	mock.messages[chat] = msgs
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()
	h := startHarness(t, Deps{BaseURL: srv.URL, PollInterval: time.Hour, Debounce: 10 * time.Millisecond},
		map[string]any{"token": mock.token}, imageFeatures())
	defer h.close()

	tree := openImageThread(t, h)
	var order []string // reading order: oldest first
	total := 0
	for _, raw := range treeBlocks(tree, "blocks") {
		b := raw
		if b["type"] != "message" {
			continue
		}
		if img, ok := b["image"].(string); ok {
			order = append(order, "img")
			total += len(img)
		} else {
			order = append(order, "text")
		}
	}
	if total > 140*1024 || total == 0 {
		t.Fatalf("picture payload %d bytes outside (0, %d]", total, 140*1024)
	}
	// Newest messages are last: the pictures sit at the end, the older messages fall back to text.
	seenImg := false
	for _, kind := range order {
		if kind == "img" {
			seenImg = true
		} else if seenImg {
			t.Fatalf("an older message got a picture before a newer one lost it: %v", order)
		}
	}
	if order[0] != "text" || order[len(order)-1] != "img" {
		t.Fatalf("expected older messages as text and the newest as a picture: %v", order)
	}
	if raw, _ := json.Marshal(tree); len(raw) > 262144 {
		t.Fatalf("tree %d bytes exceeds the page limit", len(raw))
	}
}

func TestInlineThumbnailsNeedImagePreviewFeature(t *testing.T) {
	mock := newMockCourier()
	const chat = "!AbCdEf123:beeper.local"
	mock.messages[chat] = imageMessages()
	mock.media = map[string]mediaFixture{
		"h-img": {mime: "image/png", data: fakeImage(1000)},
		"h-cap": {mime: "image/png", data: fakeImage(1000)},
	}
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()
	h := startHarness(t, Deps{BaseURL: srv.URL, PollInterval: time.Hour, Debounce: 10 * time.Millisecond},
		map[string]any{"token": mock.token}, richFeatures())
	defer h.close()

	tree := openImageThread(t, h)
	raw, _ := json.Marshal(tree)
	if strings.Contains(string(raw), `"image"`) || strings.Contains(string(raw), `"img_`) {
		t.Fatalf("a legacy Atrium must not get pictures: %s", raw)
	}
	_ = messageBlockAt(t, tree, "[Attachment: image.png]")
	if n := len(mock.mediaQueries); n != 0 {
		t.Fatalf("a legacy Atrium must not fetch media, got %d requests", n)
	}
}

func TestTappingPictureReturnsPreview(t *testing.T) {
	mock := newMockCourier()
	const chat = "!AbCdEf123:beeper.local"
	mock.messages[chat] = imageMessages()
	mock.media = map[string]mediaFixture{
		"h-img": {mime: "image/png", data: fakeImage(3000)},
		"h-cap": {mime: "image/webp", data: fakeImage(2000), shrinkFails: true, fullData: fakeImage(500000)},
	}
	srv := httptest.NewServer(mock.handler())
	defer srv.Close()
	h := startHarness(t, Deps{BaseURL: srv.URL, PollInterval: time.Hour, Debounce: 10 * time.Millisecond},
		map[string]any{"token": mock.token}, imageFeatures())
	defer h.close()
	_ = openImageThread(t, h)

	// Full picture, shrunk by Courier to the protocol-safe limits.
	res := h.call("ui/event", map[string]any{"panel": "inbox", "block": imageBlockID("m-img", "h-img"), "event": "tap"})
	result := res["result"].(map[string]any)
	preview, _ := result["preview"].(map[string]any)
	// toolkit.Preview answers with the picture alone: the page stays as it is, with no tree sent.
	if preview == nil || result["tree"] != nil {
		t.Fatalf("expected a preview and no new tree, got %d-key result", len(result))
	}
	src := preview["source"].(string)
	if !strings.HasPrefix(src, "data:image/png;base64,") || len(src) >= 1<<20 {
		t.Fatalf("preview source must be an image data address under 1 MB, got %d bytes", len(src))
	}
	if preview["title"] != "image.png" || !strings.HasPrefix(preview["caption"].(string), "Bob") {
		t.Fatalf("unexpected preview title/caption: %v", preview)
	}
	mock.mu.Lock()
	last := mock.mediaQueries[len(mock.mediaQueries)-1]
	mock.mu.Unlock()
	if last != "h-img?maxBytes=650000&maxDim=2048" {
		t.Fatalf("full picture requested with %q", last)
	}

	// A WebP Courier cannot shrink (422) comes unscaled when it fits under 680,000 bytes.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": imageBlockID("m-cap", "h-cap"), "event": "tap"})
	preview, _ = res["result"].(map[string]any)["preview"].(map[string]any)
	if preview == nil || !strings.HasPrefix(preview["source"].(string), "data:image/webp;base64,") || len(preview["source"].(string)) >= 1<<20 {
		t.Fatalf("expected the unscaled WebP as a preview, got %v", res["result"])
	}

	// Too big even unscaled: a clean message on the page, no preview, no crash.
	mock.mu.Lock()
	mock.media["h-cap"] = mediaFixture{mime: "image/webp", data: fakeImage(10), shrinkFails: true, fullData: fakeImage(700000)}
	mock.mu.Unlock()
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": imageBlockID("m-cap", "h-cap"), "event": "tap"})
	result = res["result"].(map[string]any)
	if result["preview"] != nil {
		t.Fatalf("an oversized picture must not be previewed: %v", result)
	}
	raw, _ := json.Marshal(result)
	if !strings.Contains(string(raw), "too large") {
		t.Fatalf("expected an inline too-large message: %s", raw)
	}
	assertValidUITree(t, result["tree"])

	// An unknown img_ block (stale page) keeps the page.
	res = h.call("ui/event", map[string]any{"panel": "inbox", "block": "img_" + strings.Repeat("0", 32), "event": "tap"})
	if res["error"] != nil || res["result"].(map[string]any)["keep"] != true {
		t.Fatalf("unknown picture block must keep the page: %v", res)
	}
}
