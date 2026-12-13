// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"
)

// DefaultBaseURL is Courier's default loopback Local API address.
const DefaultBaseURL = "http://127.0.0.1:23390"

// ExtensionVersion matches vitruvian-tool.json and is stamped at link time.
var ExtensionVersion = "0.3.45"

// LiveMode describes how the extension is receiving updates from Courier.
type LiveMode string

const (
	LiveModeOffline LiveMode = "offline"
	LiveModeSSE     LiveMode = "sse"
	LiveModePolling LiveMode = "polling"
)

// ErrUnauthorized indicates that Courier rejected the configured bearer token.
var ErrUnauthorized = errors.New("Courier rejected the API token; pair again or update the token in Settings")

// Chat mirrors Courier's serialized chat summary returned by search_chats / get_chat.
type Chat struct {
	ID            string `json:"id"`
	AccountID     string `json:"accountID"`
	Network       string `json:"network"`
	Title         string `json:"title"`
	Type          string `json:"type"`
	UnreadCount   int    `json:"unreadCount"`
	IsArchived    bool   `json:"isArchived"`
	IsMuted       bool   `json:"isMuted"`
	IsPinned      bool   `json:"isPinned"`
	IsLowPriority bool   `json:"isLowPriority"`
	LastActivity  string `json:"lastActivity"`
	// Preview is a one-line preview of the newest message (empty from an older Courier).
	Preview string `json:"preview,omitempty"`
}

// Participant mirrors Courier's participant entry from get_chat.
type Participant struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	IsAdmin bool   `json:"isAdmin"`
	IsSelf  bool   `json:"isSelf"`
}

// ChatDetail mirrors Courier's get_chat response.
type ChatDetail struct {
	Chat         Chat          `json:"chat"`
	Participants []Participant `json:"participants"`
}

// Attachment mirrors message attachment metadata from list_messages.
type Attachment struct {
	// ID is the media hash GET /v1/media/{hash} serves; empty from an older Courier.
	ID       string `json:"id"`
	Type     string `json:"type"`
	FileName string `json:"fileName"`
	MimeType string `json:"mimeType"`
}

// Message mirrors Courier's serialized message entry from list_messages.
type Message struct {
	ID               string       `json:"id"`
	ChatID           string       `json:"chatID"`
	AccountID        string       `json:"accountID"`
	SenderID         string       `json:"senderID"`
	SenderName       string       `json:"senderName"`
	IsSender         bool         `json:"isSender"`
	Timestamp        string       `json:"timestamp"`
	Text             string       `json:"text"`
	Attachments      []Attachment `json:"attachments"`
	ReplyToMessageID string       `json:"replyToMessageID"`
	IsEdited         bool         `json:"isEdited"`
}

// Account mirrors GET /v1/accounts entries.
type Account struct {
	AccountID string `json:"accountID"`
	Network   string `json:"network"`
	Status    string `json:"status"`
	User      struct {
		ID       string `json:"id"`
		IsSelf   bool   `json:"isSelf"`
		FullName string `json:"fullName"`
	} `json:"user"`
}

// ChangeEvent is emitted on Courier's GET /v1/events SSE stream.
type ChangeEvent struct {
	Kind      string `json:"kind"`
	ChatID    string `json:"chatID"`
	MessageID string `json:"messageID"`
	Seq       int64  `json:"seq"`
}

// SearchChatsParams defines inputs to Courier's search_chats MCP tool.
type SearchChatsParams struct {
	Inbox        string `json:"inbox,omitempty"`
	UnreadOnly   bool   `json:"unreadOnly,omitempty"`
	Query        string `json:"query,omitempty"`
	Limit        int    `json:"limit,omitempty"`
	IncludeMuted bool   `json:"includeMuted,omitempty"`
}

// SearchChatsResult mirrors Courier's search_chats response.
type SearchChatsResult struct {
	Chats        []Chat `json:"chats"`
	HasMore      bool   `json:"hasMore"`
	OldestCursor string `json:"oldestCursor"`
	NewestCursor string `json:"newestCursor"`
}

// ListMessagesResult mirrors Courier's list_messages response (newest-first).
type ListMessagesResult struct {
	Messages     []Message `json:"messages"`
	HasMore      bool      `json:"hasMore"`
	OldestCursor string    `json:"oldestCursor"`
	NewestCursor string    `json:"newestCursor"`
}

// Client talks to Courier's authenticated loopback API.
type Client struct {
	mu           sync.RWMutex
	baseURL      string
	token        string
	offline      bool
	pollInterval time.Duration
	httpClient   *http.Client
	pairClient   *http.Client
	sseClient    *http.Client
}

// NewClient constructs a Courier API client.
func NewClient(baseURL, token string, offline bool, pollInterval time.Duration) *Client {
	if strings.TrimSpace(baseURL) == "" {
		baseURL = DefaultBaseURL
	}
	if pollInterval <= 0 {
		pollInterval = 15 * time.Second
	}
	dialer := &net.Dialer{Timeout: 3 * time.Second}
	sseTransport := &http.Transport{
		DialContext:         dialer.DialContext,
		TLSHandshakeTimeout: 3 * time.Second,
		DisableKeepAlives:   false,
	}
	return &Client{
		baseURL:      strings.TrimRight(strings.TrimSpace(baseURL), "/"),
		token:        strings.TrimSpace(token),
		offline:      offline,
		pollInterval: pollInterval,
		httpClient:   &http.Client{Timeout: 6 * time.Second},
		pairClient:   &http.Client{Timeout: 65 * time.Second},
		sseClient:    &http.Client{Transport: sseTransport},
	}
}

// SetConfig updates baseURL and token safely while background watchers run.
func (c *Client) SetConfig(baseURL, token string) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if strings.TrimSpace(baseURL) == "" {
		c.baseURL = DefaultBaseURL
	} else {
		c.baseURL = strings.TrimRight(strings.TrimSpace(baseURL), "/")
	}
	c.token = strings.TrimSpace(token)
}

func (c *Client) snapshot() (baseURL, token string, offline bool) {
	c.mu.RLock()
	defer c.mu.RUnlock()
	return c.baseURL, c.token, c.offline
}

// Pair initiates one-click pairing with Courier (POST /v0/pair).
func (c *Client) Pair(ctx context.Context) (string, error) {
	baseURL, _, offline := c.snapshot()
	if offline {
		return "", errors.New("offline mode enabled")
	}
	body, err := json.Marshal(map[string]string{"clientName": "Vitruvian Atrium"})
	if err != nil {
		return "", err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, baseURL+"/v0/pair", bytes.NewReader(body))
	if err != nil {
		return "", err
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := c.pairClient.Do(req)
	if err != nil {
		return "", friendlyTransportErr(err)
	}
	defer resp.Body.Close()

	raw, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<16))
	switch resp.StatusCode {
	case http.StatusOK:
		var out struct {
			Token string `json:"token"`
		}
		if err := json.Unmarshal(raw, &out); err != nil || strings.TrimSpace(out.Token) == "" {
			return "", errors.New("Courier returned an invalid pairing response")
		}
		return out.Token, nil
	case http.StatusForbidden:
		return "", errors.New(extractHTTPError(raw, "Pairing was declined or timed out in Courier"))
	case http.StatusTooManyRequests:
		return "", errors.New(extractHTTPError(raw, "Courier pairing is busy or cooling down; try again shortly"))
	default:
		return "", errors.New(extractHTTPError(raw, fmt.Sprintf("Pairing failed (%s)", resp.Status)))
	}
}

// Accounts lists connected chat accounts via GET /v1/accounts.
func (c *Client) Accounts(ctx context.Context) ([]Account, error) {
	baseURL, token, offline := c.snapshot()
	if offline {
		return nil, errors.New("offline mode enabled")
	}
	if token == "" {
		return nil, ErrUnauthorized
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, baseURL+"/v1/accounts", nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+token)
	resp, err := c.httpClient.Do(req)
	if err != nil {
		return nil, friendlyTransportErr(err)
	}
	defer resp.Body.Close()
	raw, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if resp.StatusCode == http.StatusUnauthorized || resp.StatusCode == http.StatusForbidden {
		return nil, ErrUnauthorized
	}
	if resp.StatusCode != http.StatusOK {
		return nil, errors.New(extractHTTPError(raw, fmt.Sprintf("Courier accounts request failed (%s)", resp.Status)))
	}
	var out []Account
	if err := json.Unmarshal(raw, &out); err != nil {
		return nil, fmt.Errorf("invalid accounts payload from Courier: %w", err)
	}
	return out, nil
}

// mediaMaxResponse is the most FetchMedia ever reads, whatever maxBytes asks for.
const mediaMaxResponse = 800 * 1024

// ErrMediaTooLarge says Courier could not shrink a picture under the limit asked for.
var ErrMediaTooLarge = errors.New("the picture is too large to show here")

// FetchMedia downloads one picture from GET /v1/media/{hash}. Courier scales it to fit maxDim pixels and maxBytes
// bytes when those are above zero. The answer must be an image/* type, and is never read past the byte cap.
func (c *Client) FetchMedia(ctx context.Context, hash string, maxDim, maxBytes int) (data []byte, mimeType string, err error) {
	baseURL, token, offline := c.snapshot()
	if offline {
		return nil, "", errors.New("offline mode enabled")
	}
	if token == "" {
		return nil, "", ErrUnauthorized
	}
	if strings.TrimSpace(hash) == "" {
		return nil, "", errors.New("no picture to fetch")
	}
	q := url.Values{}
	if maxDim > 0 {
		q.Set("maxDim", strconv.Itoa(maxDim))
	}
	if maxBytes > 0 {
		q.Set("maxBytes", strconv.Itoa(maxBytes))
	}
	target := baseURL + "/v1/media/" + url.PathEscape(hash)
	if len(q) > 0 {
		target += "?" + q.Encode()
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, target, nil)
	if err != nil {
		return nil, "", err
	}
	req.Header.Set("Authorization", "Bearer "+token)
	resp, err := c.httpClient.Do(req)
	if err != nil {
		return nil, "", friendlyTransportErr(err)
	}
	defer resp.Body.Close()

	limit := mediaMaxResponse
	if maxBytes > 0 && maxBytes+4096 < limit {
		limit = maxBytes + 4096
	}
	switch resp.StatusCode {
	case http.StatusOK:
	case http.StatusUnauthorized, http.StatusForbidden:
		return nil, "", ErrUnauthorized
	case http.StatusRequestEntityTooLarge, http.StatusUnsupportedMediaType, http.StatusUnprocessableEntity:
		return nil, "", ErrMediaTooLarge
	default:
		raw, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<12))
		return nil, "", errors.New(extractHTTPError(raw, fmt.Sprintf("Courier media request failed (%s)", resp.Status)))
	}
	mimeType = strings.ToLower(strings.TrimSpace(strings.SplitN(resp.Header.Get("Content-Type"), ";", 2)[0]))
	if !strings.HasPrefix(mimeType, "image/") {
		return nil, "", fmt.Errorf("Courier returned %q, not a picture", mimeType)
	}
	data, err = io.ReadAll(io.LimitReader(resp.Body, int64(limit)+1))
	if err != nil {
		return nil, "", friendlyTransportErr(err)
	}
	if len(data) > limit {
		return nil, "", ErrMediaTooLarge
	}
	return data, mimeType, nil
}

// CallTool invokes a Courier stateless MCP tool at POST /v0/mcp.
func (c *Client) CallTool(ctx context.Context, name string, args any, out any) error {
	baseURL, token, offline := c.snapshot()
	if offline {
		return errors.New("offline mode enabled")
	}
	if token == "" {
		return ErrUnauthorized
	}
	if args == nil {
		args = map[string]any{}
	}
	payload := map[string]any{
		"jsonrpc": "2.0",
		"id":      1,
		"method":  "tools/call",
		"params": map[string]any{
			"name":      name,
			"arguments": args,
		},
	}
	body, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, baseURL+"/v0/mcp", bytes.NewReader(body))
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "application/json, text/event-stream")
	req.Header.Set("Authorization", "Bearer "+token)

	resp, err := c.httpClient.Do(req)
	if err != nil {
		return friendlyTransportErr(err)
	}
	defer resp.Body.Close()
	raw, _ := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
	if resp.StatusCode == http.StatusUnauthorized || resp.StatusCode == http.StatusForbidden {
		return ErrUnauthorized
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return errors.New(extractHTTPError(raw, fmt.Sprintf("Courier MCP error (%s)", resp.Status)))
	}

	envelopeBytes := raw
	if strings.Contains(strings.ToLower(resp.Header.Get("Content-Type")), "text/event-stream") {
		extracted, ok := extractFirstSSEJSON(raw)
		if !ok {
			return errors.New("Courier returned an empty SSE MCP response")
		}
		envelopeBytes = extracted
	}

	var env struct {
		Error *struct {
			Code    int    `json:"code"`
			Message string `json:"message"`
		} `json:"error"`
		Result *struct {
			IsError bool `json:"isError"`
			Content []struct {
				Type string `json:"type"`
				Text string `json:"text"`
			} `json:"content"`
		} `json:"result"`
	}
	if err := json.Unmarshal(envelopeBytes, &env); err != nil {
		return fmt.Errorf("invalid Courier MCP response: %w", err)
	}
	if env.Error != nil {
		if env.Error.Message != "" {
			return errors.New(env.Error.Message)
		}
		return fmt.Errorf("Courier MCP error (%d)", env.Error.Code)
	}
	if env.Result == nil {
		return errors.New("Courier returned an empty MCP result")
	}

	text := ""
	for _, item := range env.Result.Content {
		if item.Text != "" {
			text = item.Text
			break
		}
	}
	if env.Result.IsError {
		if text == "" {
			text = "Courier tool call failed"
		}
		return errors.New(text)
	}
	if out != nil && text != "" {
		if err := json.Unmarshal([]byte(text), out); err != nil {
			return fmt.Errorf("invalid %s JSON result: %w", name, err)
		}
	}
	return nil
}

// SearchChats fetches matching chats from Courier.
func (c *Client) SearchChats(ctx context.Context, p SearchChatsParams) (SearchChatsResult, error) {
	var out SearchChatsResult
	err := c.CallTool(ctx, "search_chats", p, &out)
	return out, err
}

// GetChat fetches chat metadata and participants.
func (c *Client) GetChat(ctx context.Context, chatID string) (ChatDetail, error) {
	var out ChatDetail
	err := c.CallTool(ctx, "get_chat", map[string]any{"chatID": chatID}, &out)
	return out, err
}

// ListMessages fetches a page of messages for chatID. When cursor is non-empty,
// it fetches older messages before cursor.
func (c *Client) ListMessages(ctx context.Context, chatID, cursor string) (ListMessagesResult, error) {
	args := map[string]any{"chatID": chatID}
	if cursor != "" {
		args["cursor"] = cursor
		args["direction"] = "before"
	}
	var out ListMessagesResult
	err := c.CallTool(ctx, "list_messages", args, &out)
	return out, err
}

// SendMessage sends a reply to chatID.
func (c *Client) SendMessage(ctx context.Context, chatID, text string) error {
	return c.CallTool(ctx, "send_message", map[string]any{
		"chatID": chatID,
		"text":   text,
	}, nil)
}

// ArchiveChat archives or unarchives chatID.
func (c *Client) ArchiveChat(ctx context.Context, chatID string, archived bool) error {
	return c.CallTool(ctx, "archive_chat", map[string]any{
		"chatID":   chatID,
		"archived": archived,
	}, nil)
}

// SetChatReminder sets a snooze/reminder on chatID until remindAt.
func (c *Client) SetChatReminder(ctx context.Context, chatID string, remindAt time.Time) error {
	return c.CallTool(ctx, "set_chat_reminder", map[string]any{
		"chatID": chatID,
		"reminder": map[string]any{
			"remindAtMs":               float64(remindAt.UnixMilli()),
			"dismissOnIncomingMessage": true,
		},
	}, nil)
}

// ClearChatReminder clears any active reminder on chatID.
func (c *Client) ClearChatReminder(ctx context.Context, chatID string) error {
	return c.CallTool(ctx, "clear_chat_reminder", map[string]any{"chatID": chatID}, nil)
}

// FocusApp focuses the Vitruvian Courier desktop app, optionally opening chatID.
func (c *Client) FocusApp(ctx context.Context, chatID string) error {
	args := map[string]any{}
	if chatID != "" {
		args["chatID"] = chatID
	}
	return c.CallTool(ctx, "focus_app", args, nil)
}

// WatchEvents maintains a live SSE subscription to GET /v1/events and
// automatically falls back to polling ticks when SSE returns 404 or disconnects.
func (c *Client) WatchEvents(ctx context.Context, onChange func(ChangeEvent), onMode func(LiveMode)) {
	const retrySSEAfter = 5 * time.Minute
	backoff := 2 * time.Second

	for {
		if ctx.Err() != nil {
			return
		}
		baseURL, token, offline := c.snapshot()
		if offline || token == "" {
			if onMode != nil {
				onMode(LiveModeOffline)
			}
			<-ctx.Done()
			return
		}

		req, err := http.NewRequestWithContext(ctx, http.MethodGet, baseURL+"/v1/events", nil)
		if err != nil {
			return
		}
		req.Header.Set("Accept", "text/event-stream")
		req.Header.Set("Authorization", "Bearer "+token)

		resp, err := c.sseClient.Do(req)
		if err != nil {
			if ctx.Err() != nil {
				return
			}
			if onMode != nil {
				onMode(LiveModePolling)
			}
			c.pollUntil(ctx, backoff, onChange)
			if backoff < c.pollInterval {
				backoff *= 2
				if backoff > c.pollInterval {
					backoff = c.pollInterval
				}
			}
			continue
		}

		switch resp.StatusCode {
		case http.StatusOK:
			backoff = 2 * time.Second
			streamErr := c.readSSE(ctx, resp.Body, onChange, onMode)
			resp.Body.Close()
			if ctx.Err() != nil {
				return
			}
			if streamErr != nil && onMode != nil {
				onMode(LiveModePolling)
			}
			sleepCtx(ctx, backoff)
		case http.StatusNotFound:
			resp.Body.Close()
			if onMode != nil {
				onMode(LiveModePolling)
			}
			c.pollUntil(ctx, retrySSEAfter, onChange)
		case http.StatusUnauthorized, http.StatusForbidden:
			resp.Body.Close()
			if onMode != nil {
				onMode(LiveModeOffline)
			}
			sleepCtx(ctx, c.pollInterval)
		default:
			resp.Body.Close()
			if onMode != nil {
				onMode(LiveModePolling)
			}
			c.pollUntil(ctx, backoff, onChange)
		}
	}
}

func (c *Client) readSSE(ctx context.Context, body io.Reader, onChange func(ChangeEvent), onMode func(LiveMode)) error {
	scanner := bufio.NewScanner(body)
	scanner.Buffer(make([]byte, 0, 16*1024), 1024*1024)

	var eventName string
	var dataLines []string

	flush := func() {
		if eventName == "" && len(dataLines) == 0 {
			return
		}
		payload := strings.Join(dataLines, "\n")
		switch eventName {
		case "ready":
			if onMode != nil {
				onMode(LiveModeSSE)
			}
		case "change":
			var ev ChangeEvent
			if json.Unmarshal([]byte(payload), &ev) == nil && onChange != nil {
				onChange(ev)
			}
		}
		eventName = ""
		dataLines = nil
	}

	for scanner.Scan() {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		line := scanner.Text()
		if line == "" {
			flush()
			continue
		}
		if strings.HasPrefix(line, ":") {
			continue
		}
		if val, ok := strings.CutPrefix(line, "event:"); ok {
			eventName = strings.TrimSpace(val)
		} else if val, ok := strings.CutPrefix(line, "data:"); ok {
			dataLines = append(dataLines, strings.TrimSpace(val))
		}
	}
	flush()
	if err := scanner.Err(); err != nil {
		return err
	}
	return io.EOF
}

func (c *Client) pollUntil(ctx context.Context, d time.Duration, onChange func(ChangeEvent)) {
	deadline := time.NewTimer(d)
	defer deadline.Stop()
	ticker := time.NewTicker(c.pollInterval)
	defer ticker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case <-deadline.C:
			return
		case <-ticker.C:
			if onChange != nil {
				onChange(ChangeEvent{Kind: "poll"})
			}
		}
	}
}

func sleepCtx(ctx context.Context, d time.Duration) {
	t := time.NewTimer(d)
	defer t.Stop()
	select {
	case <-ctx.Done():
	case <-t.C:
	}
}

func extractFirstSSEJSON(raw []byte) ([]byte, bool) {
	scanner := bufio.NewScanner(bytes.NewReader(raw))
	scanner.Buffer(make([]byte, 0, 16*1024), 4<<20)
	for scanner.Scan() {
		line := strings.TrimSpace(scanner.Text())
		if data, ok := strings.CutPrefix(line, "data:"); ok {
			trimmed := strings.TrimSpace(data)
			if strings.HasPrefix(trimmed, "{") {
				return []byte(trimmed), true
			}
		}
	}
	return nil, false
}

func extractHTTPError(raw []byte, fallback string) string {
	var parsed struct {
		Error string `json:"error"`
	}
	if json.Unmarshal(raw, &parsed) == nil && strings.TrimSpace(parsed.Error) != "" {
		return parsed.Error
	}
	text := strings.TrimSpace(string(raw))
	if text != "" && len(text) < 200 && !strings.HasPrefix(text, "<") {
		return text
	}
	return fallback
}

func friendlyTransportErr(err error) error {
	if errors.Is(err, context.DeadlineExceeded) {
		return errors.New("Courier took too long to respond")
	}
	return fmt.Errorf("Courier isn't running or local API isn't enabled (%v)", err)
}
