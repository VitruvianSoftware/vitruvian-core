// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit/ui"
)

// Deps configures the Courier Atrium extension.
type Deps struct {
	BaseURL      string
	Offline      bool
	Now          func() time.Time
	PollInterval time.Duration
	Debounce     time.Duration
}

type watchSnapshot struct {
	filter         string
	searchQuery    string
	selectedChatID string
}

type syncResult struct {
	chats        []Chat
	unreadTotal  int
	accounts     []Account
	connected    bool
	threadLoaded bool
	chatDetail   *ChatDetail
	messages     []Message
	hasMore      bool
	oldestCursor string
	errMsg       string
}

type extensionState struct {
	deps   Deps
	now    func() time.Time
	client *Client
	tool   *toolkit.Tool

	inbox    *toolkit.PanelHandle
	thread   *toolkit.PanelHandle
	settings *toolkit.PanelHandle

	// Preferences
	baseURL          string
	token            string
	showIslandStatus bool

	// Inbox & thread state (mutated only on Serve's goroutine)
	filter         string
	searchQuery    string
	chats          []Chat
	unreadTotal    int
	accounts       []Account
	connected      bool
	liveMode       LiveMode
	selectedChatID string
	selectedChat   *Chat
	participants   int
	messages       []Message
	hasMore        bool
	oldestCursor   string
	scrollBottom   bool
	notice         string
	errMsg         string
	chatIDByRow    map[string]string
	media          *mediaCache

	// Watcher lifecycle
	watchMu     sync.RWMutex
	watchSnap   watchSnapshot
	watchCancel context.CancelFunc
	appDone     <-chan struct{}
}

// NewTool constructs the Vitruvian Courier Atrium extension over stdin/stdout.
func NewTool(deps Deps) *toolkit.Tool {
	return NewToolWithIO(deps, os.Stdin, os.Stdout)
}

// NewToolWithIO constructs the Vitruvian Courier Atrium extension over custom streams.
func NewToolWithIO(deps Deps, in io.Reader, out io.Writer) *toolkit.Tool {
	now := deps.Now
	if now == nil {
		now = time.Now
	}
	if deps.PollInterval <= 0 {
		deps.PollInterval = 15 * time.Second
	}
	if deps.Debounce <= 0 {
		deps.Debounce = 150 * time.Millisecond
	}
	initialURL := strings.TrimSpace(deps.BaseURL)
	if initialURL == "" {
		initialURL = DefaultBaseURL
	}

	tool := toolkit.NewLink(ExtensionVersion, in, out)
	st := &extensionState{
		deps:             deps,
		now:              now,
		baseURL:          initialURL,
		showIslandStatus: true,
		filter:           "all",
		liveMode:         LiveModeOffline,
		chatIDByRow:      make(map[string]string),
		media:            newMediaCache(),
		client:           NewClient(initialURL, "", deps.Offline, deps.PollInterval),
		tool:             tool,
	}

	tool.OnStart = func(app *toolkit.App) {
		st.appDone = app.Done()
		st.loadPrefs(app)
		st.client.SetConfig(st.baseURL, st.token)
		st.syncWatchSnapshot()
		_ = st.syncStatusAndBadge(app)
		if !st.deps.Offline && st.token != "" {
			st.startWatcher()
			st.triggerAsyncSync()
		}
	}

	tool.OnPreferencesChanged = func(app *toolkit.App, values map[string]any) {
		reconfigure := false
		if v, ok := values["baseURL"].(string); ok && strings.TrimSpace(v) != "" && st.deps.BaseURL == "" {
			st.baseURL = strings.TrimRight(strings.TrimSpace(v), "/")
			reconfigure = true
		}
		if v, ok := values["token"].(string); ok {
			st.token = strings.TrimSpace(v)
			reconfigure = true
		}
		if v, ok := values["showIslandStatus"].(bool); ok {
			st.showIslandStatus = v
		}
		if reconfigure {
			st.client.SetConfig(st.baseURL, st.token)
			st.stopWatcher()
			if !st.deps.Offline && st.token != "" {
				st.startWatcher()
				st.triggerAsyncSync()
			} else {
				st.connected = false
				st.liveMode = LiveModeOffline
			}
		}
		_ = st.syncStatusAndBadge(app)
		st.renderOpenPanels(app)
	}

	st.inbox = tool.Panel("inbox",
		func(app *toolkit.App, _ *toolkit.PanelHandle) (*toolkit.UITree, error) {
			if !st.deps.Offline && st.token != "" && len(st.chats) == 0 {
				ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
				st.refreshInbox(ctx)
				cancel()
				_ = st.syncStatusAndBadge(app)
			}
			page := st.inboxPage(app)
			return &page, nil
		},
		func(app *toolkit.App, _ *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			return st.handlePanelEvent(app, "inbox", event)
		},
	)

	st.thread = tool.Panel("thread",
		func(app *toolkit.App, _ *toolkit.PanelHandle) (*toolkit.UITree, error) {
			if !st.deps.Offline && st.token != "" {
				ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
				if st.selectedChatID != "" {
					st.refreshThread(ctx, st.selectedChatID, true)
				} else if len(st.chats) == 0 {
					st.refreshInbox(ctx)
				}
				cancel()
			}
			page := st.threadWindowPage(app)
			return &page, nil
		},
		func(app *toolkit.App, _ *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			return st.handlePanelEvent(app, "thread", event)
		},
	)

	st.settings = tool.Panel("settings",
		func(app *toolkit.App, _ *toolkit.PanelHandle) (*toolkit.UITree, error) {
			page := st.settingsPage(app)
			return &page, nil
		},
		func(app *toolkit.App, _ *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			return st.handlePanelEvent(app, "settings", event)
		},
	)

	tool.Command("openCourier", func(ctx context.Context, app *toolkit.App) error {
		if st.deps.Offline {
			_ = app.Notify.HUD("Courier offline mode", "bubble.left.and.bubble.right")
			return nil
		}
		if st.token == "" {
			return toolkit.Refuse("Pair with Vitruvian Courier in Atrium Settings first.")
		}
		callCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
		defer cancel()
		if err := st.client.FocusApp(callCtx, st.selectedChatID); err != nil {
			return toolkit.Refuse(err.Error())
		}
		return nil
	})

	tool.Command("refresh", func(ctx context.Context, app *toolkit.App) error {
		if st.deps.Offline {
			return nil
		}
		if st.token == "" {
			return toolkit.Refuse("Pair with Vitruvian Courier in Atrium Settings first.")
		}
		callCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
		defer cancel()
		st.refreshInbox(callCtx)
		if st.selectedChatID != "" {
			st.refreshThread(callCtx, st.selectedChatID, false)
		}
		_ = st.syncStatusAndBadge(app)
		st.renderOpenPanels(app)
		if st.errMsg != "" {
			return toolkit.Refuse(st.errMsg)
		}
		_ = app.Notify.HUD("Courier refreshed", "arrow.clockwise")
		return nil
	})

	return tool
}

func (st *extensionState) loadPrefs(app *toolkit.App) {
	if st.deps.Offline {
		return
	}
	if st.deps.BaseURL == "" {
		if raw, err := app.Storage.Get("baseURL"); err == nil {
			if s, ok := raw.(string); ok && strings.TrimSpace(s) != "" {
				st.baseURL = strings.TrimRight(strings.TrimSpace(s), "/")
			}
		}
	}
	if raw, err := app.Storage.Get("token"); err == nil {
		if s, ok := raw.(string); ok {
			st.token = strings.TrimSpace(s)
		}
	}
	if raw, err := app.Storage.Get("showIslandStatus"); err == nil {
		if b, ok := raw.(bool); ok {
			st.showIslandStatus = b
		}
	}
}

func (st *extensionState) syncWatchSnapshot() {
	st.watchMu.Lock()
	st.watchSnap = watchSnapshot{
		filter:         st.filter,
		searchQuery:    st.searchQuery,
		selectedChatID: st.selectedChatID,
	}
	st.watchMu.Unlock()
}

func (st *extensionState) readWatchSnapshot() watchSnapshot {
	st.watchMu.RLock()
	defer st.watchMu.RUnlock()
	return st.watchSnap
}

func (st *extensionState) stopWatcher() {
	if st.watchCancel != nil {
		st.watchCancel()
		st.watchCancel = nil
	}
}

func (st *extensionState) startWatcher() {
	st.stopWatcher()
	if st.deps.Offline || st.token == "" {
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	st.watchCancel = cancel

	appDone := st.appDone
	client := st.client
	tool := st.tool
	debounce := st.deps.Debounce

	go func() {
		if appDone != nil {
			go func() {
				select {
				case <-appDone:
					cancel()
				case <-ctx.Done():
				}
			}()
		}

		trigger := make(chan struct{}, 1)
		go func() {
			var timer *time.Timer
			for {
				var timerC <-chan time.Time
				if timer != nil {
					timerC = timer.C
				}
				select {
				case <-ctx.Done():
					if timer != nil {
						timer.Stop()
					}
					return
				case <-trigger:
					if timer == nil {
						timer = time.NewTimer(debounce)
					} else {
						timer.Reset(debounce)
					}
				case <-timerC:
					timer.Stop()
					timer = nil
					snap := st.readWatchSnapshot()
					res := fetchSync(ctx, client, snap)
					if ctx.Err() != nil {
						return
					}
					tool.Post(func(app *toolkit.App) {
						st.applySyncResult(res)
						_ = st.syncStatusAndBadge(app)
						st.renderOpenPanels(app)
					})
				}
			}
		}()

		client.WatchEvents(ctx,
			func(_ ChangeEvent) {
				select {
				case trigger <- struct{}{}:
				default:
				}
			},
			func(mode LiveMode) {
				tool.Post(func(app *toolkit.App) {
					st.liveMode = mode
					if mode == LiveModeSSE {
						st.connected = true
					}
					st.renderOpenPanels(app)
				})
			},
		)
	}()
}

func (st *extensionState) triggerAsyncSync() {
	if st.deps.Offline || st.token == "" {
		return
	}
	snap := st.readWatchSnapshot()
	client := st.client
	tool := st.tool
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		res := fetchSync(ctx, client, snap)
		tool.Post(func(app *toolkit.App) {
			st.applySyncResult(res)
			_ = st.syncStatusAndBadge(app)
			st.renderOpenPanels(app)
		})
	}()
}

func searchParamsForFilter(filter, query string) SearchChatsParams {
	p := SearchChatsParams{
		Query: strings.TrimSpace(query),
		Limit: 40,
	}
	switch filter {
	case "unread":
		p.UnreadOnly = true
	case "primary":
		p.Inbox = "primary"
	case "archived":
		p.Inbox = "archive"
		p.IncludeMuted = true
	}
	return p
}

func fetchSync(ctx context.Context, client *Client, snap watchSnapshot) syncResult {
	res := syncResult{}
	searchRes, err := client.SearchChats(ctx, searchParamsForFilter(snap.filter, snap.searchQuery))
	if err != nil {
		res.errMsg = err.Error()
		res.connected = false
		return res
	}
	res.connected = true
	res.chats = searchRes.Chats

	unreadTotal := 0
	if snap.filter == "all" && strings.TrimSpace(snap.searchQuery) == "" {
		for _, c := range searchRes.Chats {
			if !c.IsArchived && !c.IsMuted {
				unreadTotal += c.UnreadCount
			}
		}
	} else {
		unreadRes, uErr := client.SearchChats(ctx, SearchChatsParams{UnreadOnly: true, Limit: 100})
		if uErr == nil {
			for _, c := range unreadRes.Chats {
				if !c.IsArchived && !c.IsMuted {
					unreadTotal += c.UnreadCount
				}
			}
		} else {
			for _, c := range searchRes.Chats {
				if !c.IsArchived && !c.IsMuted {
					unreadTotal += c.UnreadCount
				}
			}
		}
	}
	res.unreadTotal = unreadTotal

	if accts, aErr := client.Accounts(ctx); aErr == nil {
		res.accounts = accts
	}

	if snap.selectedChatID != "" {
		if detail, dErr := client.GetChat(ctx, snap.selectedChatID); dErr == nil {
			if msgs, mErr := client.ListMessages(ctx, snap.selectedChatID, ""); mErr == nil {
				res.threadLoaded = true
				res.chatDetail = &detail
				res.messages = reverseMessages(msgs.Messages)
				res.hasMore = msgs.HasMore
				res.oldestCursor = msgs.OldestCursor
			}
		}
	}
	return res
}

func (st *extensionState) applySyncResult(res syncResult) {
	if res.errMsg != "" {
		st.connected = false
		st.errMsg = res.errMsg
		return
	}
	st.connected = true
	st.errMsg = ""
	st.chats = res.chats
	for _, c := range st.chats {
		if c.ID != "" {
			st.rememberChatRow(c.ID)
		}
	}
	st.unreadTotal = res.unreadTotal
	if res.accounts != nil {
		st.accounts = res.accounts
	}
	if res.threadLoaded && res.chatDetail != nil {
		chatCopy := res.chatDetail.Chat
		st.selectedChat = &chatCopy
		st.participants = len(res.chatDetail.Participants)
		st.messages = res.messages
		st.hasMore = res.hasMore
		st.oldestCursor = res.oldestCursor
	}
}

func (st *extensionState) refreshInbox(ctx context.Context) {
	snap := st.readWatchSnapshot()
	snap.selectedChatID = ""
	res := fetchSync(ctx, st.client, snap)
	st.applySyncResult(res)
}

func (st *extensionState) refreshThread(ctx context.Context, chatID string, scrollToBottom bool) {
	detail, err := st.client.GetChat(ctx, chatID)
	if err != nil {
		st.errMsg = err.Error()
		return
	}
	msgs, err := st.client.ListMessages(ctx, chatID, "")
	if err != nil {
		st.errMsg = err.Error()
		return
	}
	st.errMsg = ""
	chatCopy := detail.Chat
	st.selectedChat = &chatCopy
	st.participants = len(detail.Participants)
	st.messages = reverseMessages(msgs.Messages)
	st.hasMore = msgs.HasMore
	st.oldestCursor = msgs.OldestCursor
	st.scrollBottom = scrollToBottom
}

func (st *extensionState) syncStatusAndBadge(app *toolkit.App) error {
	if st.deps.Offline || st.token == "" {
		_ = app.UI.Badge(nil, false)
		_, err := app.UI.Status(toolkit.StatusNone)
		return err
	}
	if st.unreadTotal > 0 {
		count := st.unreadTotal
		_ = app.UI.Badge(&count, false)
	} else {
		_ = app.UI.Badge(nil, false)
	}
	if !st.showIslandStatus {
		_, err := app.UI.Status(toolkit.StatusNone)
		return err
	}
	if !st.connected {
		_, err := app.UI.Status(toolkit.StatusFailure, toolkit.StatusOptions{
			Text: "Courier offline",
			Icon: "bubble.left.and.exclamationmark.bubble.right",
		})
		return err
	}
	if st.unreadTotal > 0 {
		_, err := app.UI.Status(toolkit.StatusAttention, toolkit.StatusOptions{
			Text:     fmt.Sprintf("%d unread in Courier", st.unreadTotal),
			Icon:     "bubble.left.and.bubble.right.fill",
			Activity: formatActivityBadge(st.unreadTotal),
		})
		return err
	}
	_, err := app.UI.Status(toolkit.StatusOK, toolkit.StatusOptions{
		Text: "Courier caught up",
		Icon: "bubble.left.and.bubble.right",
	})
	return err
}

func (st *extensionState) renderOpenPanels(app *toolkit.App) {
	if st.inbox != nil && st.inbox.IsOpen() {
		st.inbox.Render(st.inboxPage(app))
	}
	if st.thread != nil && st.thread.IsOpen() {
		st.thread.Render(st.threadWindowPage(app))
	}
	if st.settings != nil && st.settings.IsOpen() {
		st.settings.Render(st.settingsPage(app))
	}
}

func (st *extensionState) handlePanelEvent(app *toolkit.App, panelID string, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
	actionID := event.Block
	if event.Kind == "tap" {
		if a, ok := event.Action(); ok && a != "" {
			actionID = a
		}
	}

	if event.Kind == "tap" && isImageBlockID(event.Block) {
		if answer, ok := st.previewFor(app, panelID, event.Block); ok {
			return answer, nil
		}
	}

	switch {
	case event.Block == "filter":
		if vals, ok := event.Values(); ok {
			nextFilter := pickNextFilter(st.filter, vals)
			if nextFilter != st.filter {
				st.filter = nextFilter
				st.syncWatchSnapshot()
				st.refreshWithTimeout()
			}
			return st.pageAnswerFor(app, panelID), nil
		}
	case strings.HasPrefix(actionID, "filter_"):
		nextFilter := strings.TrimPrefix(actionID, "filter_")
		st.filter = nextFilter
		st.syncWatchSnapshot()
		st.refreshWithTimeout()
		return st.pageAnswerFor(app, panelID), nil

	case event.Block == "search":
		if q, ok := event.Text(); ok {
			st.searchQuery = q
			st.syncWatchSnapshot()
			st.refreshWithTimeout()
			return st.pageAnswerFor(app, panelID), nil
		}

	case event.Block == "chats" || event.Block == "window_chats":
		if row, ok := event.Row(); ok {
			if chatID, found := st.chatIDByRow[row]; found && chatID != "" {
				st.selectedChatID = chatID
				st.notice = ""
				st.errMsg = ""
				st.syncWatchSnapshot()
				if !st.deps.Offline && st.token != "" {
					ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
					st.refreshThread(ctx, chatID, true)
					cancel()
				}
				st.renderOtherOpenPanel(app, panelID)
				return st.pageAnswerFor(app, panelID), nil
			}
		}

	case event.Block == "base_url":
		if val, ok := event.Text(); ok {
			st.baseURL = normalizeBaseURL(val)
			_ = app.Storage.Set("baseURL", st.baseURL)
			st.client.SetConfig(st.baseURL, st.token)
			st.stopWatcher()
			if !st.deps.Offline && st.token != "" {
				st.startWatcher()
				st.triggerAsyncSync()
			}
			return st.pageAnswerFor(app, panelID), nil
		}

	case event.Block == "token":
		if val, ok := event.Text(); ok {
			st.token = strings.TrimSpace(val)
			_ = app.Storage.Set("token", st.token)
			st.client.SetConfig(st.baseURL, st.token)
			st.notice = ""
			st.errMsg = ""
			st.stopWatcher()
			if !st.deps.Offline && st.token != "" {
				st.refreshWithTimeout()
				st.startWatcher()
			} else {
				st.connected = false
				st.liveMode = LiveModeOffline
			}
			_ = st.syncStatusAndBadge(app)
			st.renderOtherOpenPanel(app, panelID)
			return st.pageAnswerFor(app, panelID), nil
		}

	case event.Block == "show_status":
		if on, ok := event.IsOn(); ok {
			st.showIslandStatus = on
			_ = app.Storage.Set("showIslandStatus", on)
			_ = st.syncStatusAndBadge(app)
			return st.pageAnswerFor(app, panelID), nil
		}

	case event.Block == "reply":
		if text, ok := event.Text(); ok && event.Kind == "submit" {
			trimmed := strings.TrimSpace(text)
			if trimmed == "" {
				return toolkit.Keep(), nil
			}
			if st.selectedChatID == "" || st.token == "" || st.deps.Offline {
				return toolkit.Keep(), nil
			}
			ctx, cancel := context.WithTimeout(context.Background(), 6*time.Second)
			err := st.client.SendMessage(ctx, st.selectedChatID, trimmed)
			if err != nil {
				cancel()
				st.errMsg = err.Error()
				st.notice = ""
				return st.pageAnswerFor(app, panelID), nil
			}
			st.notice = "Reply sent"
			st.errMsg = ""
			st.refreshThread(ctx, st.selectedChatID, true)
			st.refreshInbox(ctx)
			cancel()
			_ = st.syncStatusAndBadge(app)
			st.renderOtherOpenPanel(app, panelID)
			return st.pageAnswerFor(app, panelID), nil
		}
	}

	switch actionID {
	case "pair":
		if st.deps.Offline {
			st.notice = "Offline mode enabled"
			return st.pageAnswerFor(app, panelID), nil
		}
		ctx, cancel := context.WithTimeout(context.Background(), 65*time.Second)
		token, err := st.client.Pair(ctx)
		cancel()
		if err != nil {
			st.errMsg = err.Error()
			st.notice = ""
			return st.pageAnswerFor(app, panelID), nil
		}
		st.token = token
		st.errMsg = ""
		st.notice = "Paired with Vitruvian Courier"
		_ = app.Storage.Set("token", token)
		st.client.SetConfig(st.baseURL, st.token)
		st.refreshWithTimeout()
		st.startWatcher()
		_ = st.syncStatusAndBadge(app)
		st.renderOtherOpenPanel(app, panelID)
		return st.pageAnswerFor(app, panelID), nil

	case "test_conn":
		if st.deps.Offline {
			st.notice = "Offline mode enabled"
			return st.pageAnswerFor(app, panelID), nil
		}
		st.refreshWithTimeout()
		if st.errMsg == "" {
			st.notice = fmt.Sprintf("Connected (%d chats loaded)", len(st.chats))
		}
		_ = st.syncStatusAndBadge(app)
		st.renderOtherOpenPanel(app, panelID)
		return st.pageAnswerFor(app, panelID), nil

	case "disconnect":
		st.stopWatcher()
		st.token = ""
		st.connected = false
		st.liveMode = LiveModeOffline
		st.chats = nil
		st.unreadTotal = 0
		st.selectedChatID = ""
		st.selectedChat = nil
		st.messages = nil
		st.errMsg = ""
		st.notice = "Disconnected from Courier"
		_ = app.Storage.Set("token", "")
		st.client.SetConfig(st.baseURL, "")
		st.syncWatchSnapshot()
		_ = st.syncStatusAndBadge(app)
		st.renderOtherOpenPanel(app, panelID)
		return st.pageAnswerFor(app, panelID), nil

	case "open_settings":
		if app.Supports(toolkit.FeatureOpenSettings) {
			return toolkit.OpenWindow("settings"), nil
		}
		st.notice = "Open Settings -> Extensions -> Vitruvian Courier."
		return st.pageAnswerFor(app, panelID), nil

	case "refresh":
		if !st.deps.Offline && st.token != "" {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			st.refreshInbox(ctx)
			if st.selectedChatID != "" {
				st.refreshThread(ctx, st.selectedChatID, false)
			}
			cancel()
			_ = st.syncStatusAndBadge(app)
			st.renderOtherOpenPanel(app, panelID)
		}
		return st.pageAnswerFor(app, panelID), nil

	case "back":
		st.selectedChatID = ""
		st.selectedChat = nil
		st.messages = nil
		st.hasMore = false
		st.oldestCursor = ""
		st.notice = ""
		st.errMsg = ""
		st.syncWatchSnapshot()
		return st.pageAnswerFor(app, panelID), nil

	case "pop_out":
		return toolkit.OpenWindow("thread"), nil

	case "archive", "unarchive":
		if st.selectedChatID != "" && !st.deps.Offline && st.token != "" {
			archived := actionID == "archive"
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			err := st.client.ArchiveChat(ctx, st.selectedChatID, archived)
			if err != nil {
				cancel()
				st.errMsg = err.Error()
				return st.pageAnswerFor(app, panelID), nil
			}
			st.errMsg = ""
			if archived {
				st.notice = "Archived chat"
			} else {
				st.notice = "Unarchived chat"
			}
			st.refreshThread(ctx, st.selectedChatID, false)
			st.refreshInbox(ctx)
			cancel()
			_ = st.syncStatusAndBadge(app)
			st.renderOtherOpenPanel(app, panelID)
		}
		return st.pageAnswerFor(app, panelID), nil

	case "snooze_1h", "snooze_tomorrow":
		if st.selectedChatID != "" && !st.deps.Offline && st.token != "" {
			target := st.now().Add(time.Hour)
			label := "Snoozed for 1 hour"
			if actionID == "snooze_tomorrow" {
				now := st.now()
				y, m, d := now.Add(24 * time.Hour).Date()
				target = time.Date(y, m, d, 9, 0, 0, 0, now.Location())
				label = "Snoozed until tomorrow 9:00 AM"
			}
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			err := st.client.SetChatReminder(ctx, st.selectedChatID, target)
			cancel()
			if err != nil {
				st.errMsg = err.Error()
			} else {
				st.errMsg = ""
				st.notice = label
			}
			st.renderOtherOpenPanel(app, panelID)
		}
		return st.pageAnswerFor(app, panelID), nil

	case "clear_reminder":
		if st.selectedChatID != "" && !st.deps.Offline && st.token != "" {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			err := st.client.ClearChatReminder(ctx, st.selectedChatID)
			cancel()
			if err != nil {
				st.errMsg = err.Error()
			} else {
				st.errMsg = ""
				st.notice = "Reminder cleared"
			}
			st.renderOtherOpenPanel(app, panelID)
		}
		return st.pageAnswerFor(app, panelID), nil

	case "open_courier":
		if !st.deps.Offline && st.token != "" {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			err := st.client.FocusApp(ctx, st.selectedChatID)
			cancel()
			if err != nil {
				st.errMsg = err.Error()
			} else {
				st.errMsg = ""
				st.notice = "Opened in Vitruvian Courier"
			}
		}
		return st.pageAnswerFor(app, panelID), nil

	case "load_earlier":
		if st.selectedChatID != "" && st.oldestCursor != "" && !st.deps.Offline && st.token != "" {
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			older, err := st.client.ListMessages(ctx, st.selectedChatID, st.oldestCursor)
			cancel()
			if err != nil {
				st.errMsg = err.Error()
			} else {
				st.errMsg = ""
				prepended := reverseMessages(older.Messages)
				st.messages = append(prepended, st.messages...)
				st.hasMore = older.HasMore
				st.oldestCursor = older.OldestCursor
				st.scrollBottom = false
			}
		}
		return st.pageAnswerFor(app, panelID), nil
	}

	return toolkit.Keep(), nil
}

func (st *extensionState) refreshWithTimeout() {
	if st.deps.Offline || st.token == "" {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	st.refreshInbox(ctx)
	if st.selectedChatID != "" {
		st.refreshThread(ctx, st.selectedChatID, false)
	}
}

func (st *extensionState) renderOtherOpenPanel(app *toolkit.App, except string) {
	if except != "inbox" && st.inbox != nil && st.inbox.IsOpen() {
		st.inbox.Render(st.inboxPage(app))
	}
	if except != "thread" && st.thread != nil && st.thread.IsOpen() {
		st.thread.Render(st.threadWindowPage(app))
	}
	if except != "settings" && st.settings != nil && st.settings.IsOpen() {
		st.settings.Render(st.settingsPage(app))
	}
}

func (st *extensionState) pageAnswerFor(app *toolkit.App, panelID string) toolkit.PanelAnswer {
	switch panelID {
	case "thread":
		return toolkit.Page(st.threadWindowPage(app))
	case "settings":
		return toolkit.Page(st.settingsPage(app))
	default:
		return toolkit.Page(st.inboxPage(app))
	}
}

func (st *extensionState) inboxPage(app *toolkit.App) toolkit.UITree {
	if st.token == "" {
		blocks := []toolkit.UIBlock{
			st.heading(app, "Vitruvian Courier", true),
			ui.Text("Pair Atrium with your local Courier app to read, triage, snooze, and reply from the island.", ui.TextOptions{Style: ui.Secondary}),
		}
		blocks = st.appendBannerBlocks(blocks)
		blocks = append(blocks,
			ui.Button("pair", "Pair with Courier", ui.ButtonOptions{Style: ui.Prominent, Disabled: st.deps.Offline}),
			ui.Button("open_settings", "Open Settings", ui.ButtonOptions{Style: ui.Plain}),
		)
		return ui.Tree(blocks...)
	}

	if st.selectedChatID != "" {
		return st.inlineThreadPage(app)
	}

	if app.Supports(toolkit.FeaturePinnedBars) {
		return st.pinnedInboxPage(app)
	}

	statusLine := st.statusSummary()
	blocks := []toolkit.UIBlock{
		st.heading(app, "Vitruvian Courier", true),
		ui.Text(statusLine, ui.TextOptions{Style: ui.Caption}),
	}

	if app.Supports(toolkit.FeatureChips) {
		blocks = append(blocks, ui.Chips("filter", []toolkit.UIChipOption{
			{Value: "all", Title: "All", On: st.filter == "all"},
			{Value: "unread", Title: "Unread", On: st.filter == "unread"},
			{Value: "primary", Title: "Primary", On: st.filter == "primary"},
			{Value: "archived", Title: "Archived", On: st.filter == "archived"},
		}))
	} else {
		blocks = append(blocks,
			ui.Button("filter_all", filterLabel("All", st.filter == "all")),
			ui.Button("filter_unread", filterLabel("Unread", st.filter == "unread")),
			ui.Button("filter_primary", filterLabel("Primary", st.filter == "primary")),
			ui.Button("filter_archived", filterLabel("Archived", st.filter == "archived")),
		)
	}

	blocks = append(blocks, ui.Field("search", ui.FieldOptions{
		Placeholder: "Search chats...",
		Value:       st.searchQuery,
	}))
	blocks = st.appendBannerBlocks(blocks)

	if len(st.chats) == 0 {
		blocks = append(blocks, ui.Text("No matching chats.", ui.TextOptions{Style: ui.Secondary}))
	} else {
		rows := make([]toolkit.UIListRow, 0, len(st.chats))
		seen := make(map[string]struct{}, len(st.chats))
		for _, c := range st.chats {
			if c.ID == "" {
				continue
			}
			row := st.chatRow(app, c)
			if _, dup := seen[row.ID]; dup {
				continue
			}
			seen[row.ID] = struct{}{}
			rows = append(rows, row)
			if len(rows) >= 40 {
				break
			}
		}
		blocks = append(blocks, ui.List("chats", rows))
	}

	blocks = append(blocks, st.actionsOrButtons(app, "inbox_actions", []toolkit.UIAction{
		ui.Action("refresh", "Refresh", ui.ActionOptions{Icon: "arrow.clockwise"}),
		ui.Action("open_courier", "Open Courier", ui.ActionOptions{Icon: "arrow.up.forward.app"}),
		ui.Action("open_settings", "Settings", ui.ActionOptions{Icon: "gearshape"}),
	})...)

	return ui.Tree(blocks...)
}

func (st *extensionState) inlineThreadPage(app *toolkit.App) toolkit.UITree {
	if app.Supports(toolkit.FeaturePinnedBars) {
		return st.pinnedThreadPage(app, false)
	}
	title, meta := st.selectedHeaderText()
	blocks := []toolkit.UIBlock{
		st.heading(app, title, true),
		ui.If(meta != "", ui.Text(meta, ui.TextOptions{Style: ui.Caption})),
	}

	const inlineLimit = 8
	visible := st.messages
	if len(visible) > inlineLimit {
		visible = visible[len(visible)-inlineLimit:]
	}
	if len(visible) == 0 {
		blocks = append(blocks, ui.Text("No messages in this conversation yet.", ui.TextOptions{Style: ui.Secondary}))
	} else {
		blocks = append(blocks, st.messageBlocks(app, visible)...)
	}

	blocks = st.appendBannerBlocks(blocks)

	archiveAction := ui.Action("archive", "Archive", ui.ActionOptions{Icon: "archivebox"})
	if st.selectedChat != nil && st.selectedChat.IsArchived {
		archiveAction = ui.Action("unarchive", "Unarchive", ui.ActionOptions{Icon: "tray.and.arrow.up"})
	}

	blocks = append(blocks, st.actionsOrButtons(app, "thread_actions", []toolkit.UIAction{
		ui.Action("back", "Back", ui.ActionOptions{Icon: "chevron.left"}),
		ui.Action("pop_out", "Pop Out", ui.ActionOptions{Icon: "macwindow"}),
		archiveAction,
		ui.Action("snooze_1h", "Snooze 1h", ui.ActionOptions{Icon: "bell.slash"}),
		ui.Action("open_courier", "Open", ui.ActionOptions{Icon: "arrow.up.forward.app"}),
	})...)

	blocks = append(blocks, st.composerField(app, "reply", "Reply...", ""))
	if st.scrollBottom && app.Supports(toolkit.FeatureComposer) {
		return ui.TreeAtBottom(blocks...)
	}
	return ui.Tree(blocks...)
}

func (st *extensionState) threadWindowPage(app *toolkit.App) toolkit.UITree {
	if st.token == "" {
		blocks := []toolkit.UIBlock{
			st.heading(app, "Vitruvian Courier", true),
			ui.Text("Pair Atrium with Vitruvian Courier in Settings to view conversations.", ui.TextOptions{Style: ui.Secondary}),
			ui.Button("open_settings", "Open Settings", ui.ButtonOptions{Style: ui.Prominent}),
		}
		return ui.Tree(blocks...)
	}

	if st.selectedChatID == "" {
		blocks := []toolkit.UIBlock{
			st.heading(app, "Select a Conversation", true),
			ui.Text("Pick a chat below or open one from the Courier island panel.", ui.TextOptions{Style: ui.Secondary}),
		}
		blocks = st.appendBannerBlocks(blocks)
		if len(st.chats) > 0 {
			rows := make([]toolkit.UIListRow, 0, 10)
			seen := make(map[string]struct{}, 10)
			for _, c := range st.chats {
				if c.ID == "" {
					continue
				}
				row := st.chatRow(app, c)
				if _, dup := seen[row.ID]; dup {
					continue
				}
				seen[row.ID] = struct{}{}
				rows = append(rows, row)
				if len(rows) >= 10 {
					break
				}
			}
			blocks = append(blocks, ui.List("window_chats", rows))
		} else {
			blocks = append(blocks, ui.Button("refresh", "Refresh Inbox"))
		}
		return ui.Tree(blocks...)
	}

	if app.Supports(toolkit.FeaturePinnedBars) {
		return st.pinnedThreadPage(app, true)
	}

	title, meta := st.selectedHeaderText()
	blocks := []toolkit.UIBlock{
		st.heading(app, title, true),
		ui.If(meta != "", ui.Text(meta, ui.TextOptions{Style: ui.Caption})),
	}

	if st.hasMore && st.oldestCursor != "" {
		blocks = append(blocks, ui.Button("load_earlier", "Load earlier messages", ui.ButtonOptions{Style: ui.Plain}))
	}

	const windowLimit = 30
	const maxWindowMessages = 180
	visible := st.messages
	if len(visible) > windowLimit && !st.hasMore {
		visible = visible[len(visible)-windowLimit:]
	}
	if len(visible) > maxWindowMessages {
		visible = visible[len(visible)-maxWindowMessages:]
	}
	if len(visible) == 0 {
		blocks = append(blocks, ui.Text("No messages in this conversation yet.", ui.TextOptions{Style: ui.Secondary}))
	} else {
		blocks = append(blocks, st.messageBlocks(app, visible)...)
	}

	blocks = st.appendBannerBlocks(blocks)

	archiveAction := ui.Action("archive", "Archive", ui.ActionOptions{Icon: "archivebox"})
	if st.selectedChat != nil && st.selectedChat.IsArchived {
		archiveAction = ui.Action("unarchive", "Unarchive", ui.ActionOptions{Icon: "tray.and.arrow.up"})
	}

	blocks = append(blocks, st.actionsOrButtons(app, "window_actions", []toolkit.UIAction{
		archiveAction,
		ui.Action("snooze_1h", "Snooze 1h", ui.ActionOptions{Icon: "bell.slash"}),
		ui.Action("snooze_tomorrow", "Tomorrow", ui.ActionOptions{Icon: "sun.max"}),
		ui.Action("clear_reminder", "Clear Snooze", ui.ActionOptions{Icon: "bell"}),
		ui.Action("open_courier", "Open in Courier", ui.ActionOptions{Icon: "arrow.up.forward.app"}),
		ui.Action("refresh", "Refresh", ui.ActionOptions{Icon: "arrow.clockwise"}),
	})...)

	blocks = append(blocks, st.composerField(app, "reply", "Write a reply...", ""))
	if st.scrollBottom && app.Supports(toolkit.FeatureComposer) {
		return ui.TreeAtBottom(blocks...)
	}
	return ui.Tree(blocks...)
}

func (st *extensionState) settingsPage(app *toolkit.App) toolkit.UITree {
	connValue := "Not paired"
	switch {
	case st.deps.Offline:
		connValue = "Offline mode"
	case st.token != "" && st.connected && st.liveMode == LiveModeSSE:
		connValue = "Connected (SSE live)"
	case st.token != "" && st.connected && st.liveMode == LiveModePolling:
		connValue = "Connected (15s polling)"
	case st.token != "" && st.connected:
		connValue = "Connected"
	case st.token != "":
		connValue = "Courier unreachable"
	}

	blocks := []toolkit.UIBlock{
		st.heading(app, "Connection", true),
		ui.Row("Status", ui.RowOptions{
			Icon:     "antenna.radiowaves.left.and.right",
			Trailing: connValue,
		}),
		ui.If(len(st.accounts) > 0, ui.Row("Accounts", ui.RowOptions{
			Icon:     "person.2",
			Trailing: fmt.Sprintf("%d connected", len(st.accounts)),
		})),
	}
	blocks = st.appendBannerBlocks(blocks)

	blocks = append(blocks,
		ui.Button("pair", "Pair with Courier", ui.ButtonOptions{Style: ui.Prominent, Disabled: st.deps.Offline}),
		ui.Field("base_url", ui.FieldOptions{
			Title:       "Courier API URL",
			Value:       st.baseURL,
			Placeholder: DefaultBaseURL,
			Help:        st.helpText(app, "Loopback URL where Courier's Local API listens."),
		}),
		ui.Field("token", ui.FieldOptions{
			Title:       "API Token",
			Value:       st.token,
			Placeholder: "Paste token or click Pair with Courier",
			Kind:        ui.FieldSecret,
			Help:        st.helpText(app, "Stored in Atrium encrypted extension preferences."),
		}),
		ui.Button("test_conn", "Test Connection", ui.ButtonOptions{Style: ui.Plain, Disabled: st.token == "" || st.deps.Offline}),
		ui.If(st.token != "", ui.Button("disconnect", "Disconnect", ui.ButtonOptions{Style: ui.Destructive})),
		ui.Divider(),
		st.heading(app, "Display", true),
		ui.Toggle("show_status", "Show unread status on closed island", st.showIslandStatus, ui.ToggleOptions{
			Help: st.helpText(app, "Shows unread count badge and live Courier status beside the island."),
		}),
	)

	return ui.Tree(blocks...)
}

func (st *extensionState) appendBannerBlocks(blocks []toolkit.UIBlock) []toolkit.UIBlock {
	if st.errMsg != "" {
		blocks = append(blocks, ui.Text(st.errMsg, ui.TextOptions{Style: ui.Caption, Lines: 3}))
	} else if st.notice != "" {
		blocks = append(blocks, ui.Text(st.notice, ui.TextOptions{Style: ui.Caption, Lines: 2}))
	}
	return blocks
}

func (st *extensionState) heading(app *toolkit.App, title string, section bool) toolkit.UIBlock {
	if section && app.Supports(toolkit.FeatureSections) {
		return ui.Heading(title, ui.HeadingOptions{Section: true})
	}
	return ui.Heading(title)
}

func (st *extensionState) helpText(app *toolkit.App, text string) toolkit.UIText {
	if app.Supports(toolkit.FeatureSections) {
		return text
	}
	return nil
}

func (st *extensionState) actionsOrButtons(app *toolkit.App, id string, items []toolkit.UIAction) []toolkit.UIBlock {
	if app.Supports(toolkit.FeatureActions) {
		return []toolkit.UIBlock{ui.Actions(id, items)}
	}
	out := make([]toolkit.UIBlock, 0, len(items))
	for _, item := range items {
		style := ui.Plain
		if item.Style != nil {
			style = *item.Style
		}
		disabled := item.Enabled != nil && !*item.Enabled
		out = append(out, ui.Button(item.ID, item.Title, ui.ButtonOptions{
			Style:    style,
			Disabled: disabled,
		}))
	}
	return out
}

func (st *extensionState) composerField(app *toolkit.App, id, placeholder, value string) toolkit.UIBlock {
	opts := ui.FieldOptions{
		Placeholder: placeholder,
		Value:       value,
	}
	if app.Supports(toolkit.FeatureComposer) {
		opts.SubmitIcon = "arrow.up.circle.fill"
		opts.ClearOnSubmit = true
	}
	return ui.Field(id, opts)
}

func chatRowID(chatID string) string {
	sum := sha256.Sum256([]byte(chatID))
	return "chat_" + hex.EncodeToString(sum[:16])
}

func (st *extensionState) rememberChatRow(chatID string) string {
	if st.chatIDByRow == nil {
		st.chatIDByRow = make(map[string]string)
	}
	if len(st.chatIDByRow) > 2000 {
		pruned := make(map[string]string, len(st.chats)+2)
		for _, c := range st.chats {
			if c.ID != "" {
				pruned[chatRowID(c.ID)] = c.ID
			}
		}
		if st.selectedChatID != "" {
			pruned[chatRowID(st.selectedChatID)] = st.selectedChatID
		}
		st.chatIDByRow = pruned
	}
	rowID := chatRowID(chatID)
	st.chatIDByRow[rowID] = chatID
	return rowID
}

func (st *extensionState) chatRow(app *toolkit.App, c Chat) toolkit.UIListRow {
	title := strings.TrimSpace(c.Title)
	if title == "" {
		title = c.ID
	}
	subtitleParts := []string{displayNetwork(c.Network)}
	if c.IsPinned {
		subtitleParts = append(subtitleParts, "Pinned")
	}
	if c.IsMuted {
		subtitleParts = append(subtitleParts, "Muted")
	}
	if c.IsArchived {
		subtitleParts = append(subtitleParts, "Archived")
	}
	icon := networkIcon(c.Network)
	row := toolkit.UIListRow{
		ID:       st.rememberChatRow(c.ID),
		Title:    title,
		Subtitle: strings.Join(subtitleParts, " · "),
		Icon:     &icon,
		Trailing: formatRelativeTime(c.LastActivity, st.now()),
	}
	if app.Supports(toolkit.FeatureRichRows) {
		if c.UnreadCount > 0 {
			row.Badge = formatActivityBadge(c.UnreadCount)
			yes := true
			row.Emphasis = &yes
		}
	}
	return row
}

func messageSender(m Message) string {
	sender := strings.TrimSpace(m.SenderName)
	if m.IsSender {
		sender = "You"
	} else if sender == "" {
		sender = m.SenderID
	}
	return sender
}

func (st *extensionState) messageBlocks(app *toolkit.App, msgs []Message) []toolkit.UIBlock {
	blocks := make([]toolkit.UIBlock, 0, len(msgs))
	useRich := app.Supports(toolkit.FeatureMessages)
	markdown := app.Supports(toolkit.FeatureMessageMarkdown)
	pictures := st.inlinePictures(app, msgs, messageSender)
	for i, m := range msgs {
		sender := messageSender(m)
		body := messageDisplayText(m)
		ts := formatMessageTime(m.Timestamp)
		var caption toolkit.UIText
		if m.IsEdited {
			caption = "Edited"
		}
		if useRich {
			opts := ui.MessageOptions{
				Sender:    sender,
				Timestamp: ts,
				Outgoing:  m.IsSender,
				Caption:   caption,
				// Only real text is Markdown: a placeholder like "[Attachment: a_b.png]" is drawn as written.
				Markdown: markdown && strings.TrimSpace(m.Text) != "",
			}
			if pic, ok := pictures[i]; ok {
				// The picture says what the "[Attachment: ...]" placeholder would, so only real text or the
				// other attachments stay in words; a captionless picture has an empty body.
				body0 := body
				body = pictureCaption(m, pic.attachment)
				opts.ID = pic.blockID
				opts.Image = pic.dataURI
				opts.ImageAlt = pic.alt
				opts.Fallback = body0
			}
			blocks = append(blocks, ui.Message(body, opts))
		} else {
			line := fmt.Sprintf("%s: %s", sender, body)
			if ts != "" {
				line = fmt.Sprintf("%s (%s): %s", sender, ts, body)
			}
			blocks = append(blocks, ui.Text(line, ui.TextOptions{Style: ui.Body, Lines: 4}))
		}
	}
	return blocks
}

func (st *extensionState) selectedHeaderText() (title, meta string) {
	if st.selectedChat != nil {
		title = strings.TrimSpace(st.selectedChat.Title)
		if title == "" {
			title = st.selectedChat.ID
		}
		parts := []string{displayNetwork(st.selectedChat.Network)}
		if st.participants > 0 {
			parts = append(parts, fmt.Sprintf("%d participants", st.participants))
		}
		if st.selectedChat.IsArchived {
			parts = append(parts, "Archived")
		}
		return title, strings.Join(parts, " · ")
	}
	return st.selectedChatID, ""
}

func (st *extensionState) statusSummary() string {
	modeLabel := "Offline"
	switch st.liveMode {
	case LiveModeSSE:
		modeLabel = "Live"
	case LiveModePolling:
		modeLabel = "Polling"
	default:
		if st.connected {
			modeLabel = "Connected"
		}
	}
	if !st.connected && !st.deps.Offline {
		modeLabel = "Unreachable"
	}
	if st.unreadTotal > 0 {
		return fmt.Sprintf("%d unread · %s", st.unreadTotal, modeLabel)
	}
	return fmt.Sprintf("Caught up · %s", modeLabel)
}

func reverseMessages(in []Message) []Message {
	if len(in) <= 1 {
		out := make([]Message, len(in))
		copy(out, in)
		return out
	}
	out := make([]Message, len(in))
	for i := range in {
		out[len(in)-1-i] = in[i]
	}
	return out
}

func messageDisplayText(m Message) string {
	text := strings.TrimSpace(m.Text)
	if text != "" {
		return text
	}
	if len(m.Attachments) > 0 {
		att := m.Attachments[0]
		label := att.FileName
		if label == "" {
			label = att.Type
		}
		if label == "" {
			label = "file"
		}
		return "[Attachment: " + label + "]"
	}
	return "[Message]"
}

func formatMessageTime(ts string) string {
	if ts == "" {
		return ""
	}
	t, err := time.Parse(time.RFC3339Nano, ts)
	if err != nil {
		t, err = time.Parse(time.RFC3339, ts)
		if err != nil {
			return ts
		}
	}
	return t.Local().Format("15:04")
}

func formatRelativeTime(ts string, now time.Time) string {
	if ts == "" {
		return ""
	}
	t, err := time.Parse(time.RFC3339Nano, ts)
	if err != nil {
		t, err = time.Parse(time.RFC3339, ts)
		if err != nil {
			return ""
		}
	}
	diff := now.Sub(t)
	if diff < time.Minute {
		return "now"
	}
	if diff < time.Hour {
		return fmt.Sprintf("%dm", int(diff.Minutes()))
	}
	if diff < 24*time.Hour {
		return fmt.Sprintf("%dh", int(diff.Hours()))
	}
	if diff < 7*24*time.Hour {
		return t.Local().Format("Mon")
	}
	return t.Local().Format("Jan 2")
}

func displayNetwork(network string) string {
	trimmed := strings.TrimSpace(network)
	switch strings.ToLower(trimmed) {
	case "imessage":
		return "iMessage"
	case "whatsapp":
		return "WhatsApp"
	case "signal":
		return "Signal"
	case "slack":
		return "Slack"
	case "gchat", "googlechat":
		return "Google Chat"
	case "telegram":
		return "Telegram"
	case "sms":
		return "SMS"
	case "discord":
		return "Discord"
	case "":
		return "Chat"
	default:
		return strings.ToUpper(trimmed[:1]) + trimmed[1:]
	}
}

func networkIcon(network string) string {
	switch strings.ToLower(strings.TrimSpace(network)) {
	case "imessage", "sms":
		return "message.fill"
	case "slack", "discord":
		return "number"
	case "signal":
		return "lock.fill"
	case "telegram":
		return "paperplane.fill"
	default:
		return "bubble.left.fill"
	}
}

func formatActivityBadge(n int) string {
	if n > 99 {
		return "99+"
	}
	return fmt.Sprintf("%d", n)
}

func pickNextFilter(current string, vals []string) string {
	for _, v := range vals {
		if v != current {
			return v
		}
	}
	if len(vals) == 0 {
		return "all"
	}
	return current
}

func filterLabel(title string, active bool) string {
	if active {
		return "• " + title
	}
	return title
}

func normalizeBaseURL(raw string) string {
	trimmed := strings.TrimRight(strings.TrimSpace(raw), "/")
	if trimmed == "" {
		return DefaultBaseURL
	}
	return trimmed
}
