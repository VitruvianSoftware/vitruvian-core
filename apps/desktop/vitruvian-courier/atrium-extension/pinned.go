// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package main

import (
	"strings"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit/ui"
)

// The pinned layouts (toolkit.FeaturePinnedBars): the controls stay put at the top and bottom of the panel while
// the chat list or the messages scroll between them. An Atrium without the feature gets the flat layouts in
// extension.go, which draw the same things in one scrolling column.

const (
	// pinnedInlineMessages is how many of the newest messages the island thread shows; the window shows more.
	pinnedInlineMessages = 30
	// pinnedWindowMessages caps the window thread, so header + load-older + messages + footer stay far under the
	// protocol's 200 blocks.
	pinnedWindowMessages = 150
)

// pinnedInboxPage is the chat list with its filter chips and search field pinned on top, and a footer only when
// there is something to say (an error, a notice, or no connection to show chats from).
func (st *extensionState) pinnedInboxPage(app *toolkit.App) toolkit.UITree {
	var header []toolkit.UIBlock
	if app.Supports(toolkit.FeatureChips) {
		header = append(header, ui.Chips("filter", []toolkit.UIChipOption{
			{Value: "all", Title: "All", On: st.filter == "all"},
			{Value: "unread", Title: "Unread", On: st.filter == "unread"},
			{Value: "primary", Title: "Primary", On: st.filter == "primary"},
			{Value: "archived", Title: "Archived", On: st.filter == "archived"},
		}))
	} else {
		header = append(header,
			ui.Button("filter_all", filterLabel("All", st.filter == "all")),
			ui.Button("filter_unread", filterLabel("Unread", st.filter == "unread")),
			ui.Button("filter_primary", filterLabel("Primary", st.filter == "primary")),
			ui.Button("filter_archived", filterLabel("Archived", st.filter == "archived")),
		)
	}
	header = append(header, ui.Field("search", ui.FieldOptions{
		Placeholder: "Search chats...",
		Value:       st.searchQuery,
	}))

	var blocks []toolkit.UIBlock
	rows := st.pinnedChatRows(app, 40)
	if len(rows) == 0 {
		blocks = append(blocks, ui.Text("No matching chats.", ui.TextOptions{Style: ui.Secondary}))
	} else {
		blocks = append(blocks, ui.List("chats", rows))
	}

	var footer []toolkit.UIBlock
	footer = st.appendBannerBlocks(footer)
	if !st.connected && len(footer) == 0 {
		text := "Not connected to Courier."
		if st.deps.Offline {
			text = "Courier is in offline mode."
		}
		footer = append(footer, ui.Text(text, ui.TextOptions{Style: ui.Caption, Lines: 2}))
	}
	if !st.connected || len(rows) == 0 {
		footer = append(footer, st.actionsOrButtons(app, "inbox_actions", []toolkit.UIAction{
			ui.Action("refresh", "Refresh", ui.ActionOptions{Icon: "arrow.clockwise"}),
			ui.Action("open_courier", "Open Courier", ui.ActionOptions{Icon: "arrow.up.forward.app"}),
			ui.Action("open_settings", "Settings", ui.ActionOptions{Icon: "gearshape"}),
		})...)
	}
	return ui.Pinned(ui.Tree(blocks...), header, footer)
}

// pinnedChatRows are the list rows of the chats, newest first, at most limit.
func (st *extensionState) pinnedChatRows(app *toolkit.App, limit int) []toolkit.UIListRow {
	rows := make([]toolkit.UIListRow, 0, min(len(st.chats), limit))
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
		// A chat with a preview shows it under the name (its flags first, the network is the row's icon); one
		// without keeps the network and flags line.
		if c.Preview != "" {
			row.Subtitle = chatPreviewSubtitle(c)
		}
		rows = append(rows, row)
		if len(rows) >= limit {
			break
		}
	}
	return rows
}

// chatPreviewSubtitle is "Pinned · Muted · You: see you at 5": the chat's flags, then its newest message.
func chatPreviewSubtitle(c Chat) string {
	var parts []string
	if c.IsPinned {
		parts = append(parts, "Pinned")
	}
	if c.IsMuted {
		parts = append(parts, "Muted")
	}
	if c.IsArchived {
		parts = append(parts, "Archived")
	}
	parts = append(parts, c.Preview)
	return strings.Join(parts, " · ")
}

// pinnedThreadPage is a conversation with its triage bar and title pinned on top, the messages scrolling in
// between, and the composer (with any error or notice above it) pinned below. window is the pop-out window; the
// island's thread has Back and Pop Out instead of the window's snooze choices.
func (st *extensionState) pinnedThreadPage(app *toolkit.App, window bool) toolkit.UITree {
	title, meta := st.selectedHeaderText()
	network := ""
	if st.selectedChat != nil {
		network = st.selectedChat.Network
	}

	archiveAction := ui.Action("archive", "Archive", ui.ActionOptions{Icon: "archivebox"})
	if st.selectedChat != nil && st.selectedChat.IsArchived {
		archiveAction = ui.Action("unarchive", "Unarchive", ui.ActionOptions{Icon: "tray.and.arrow.up"})
	}
	var header []toolkit.UIBlock
	if window {
		header = append(header, st.actionsOrButtons(app, "window_actions", []toolkit.UIAction{
			archiveAction,
			ui.Action("snooze_1h", "Snooze 1h", ui.ActionOptions{Icon: "bell.slash"}),
			ui.Action("snooze_tomorrow", "Tomorrow", ui.ActionOptions{Icon: "sun.max"}),
			ui.Action("clear_reminder", "Clear Snooze", ui.ActionOptions{Icon: "bell"}),
			ui.Action("refresh", "Refresh", ui.ActionOptions{Icon: "arrow.clockwise"}),
			ui.Action("open_courier", "Open", ui.ActionOptions{Icon: "arrow.up.forward.app"}),
		})...)
	} else {
		header = append(header, st.actionsOrButtons(app, "thread_actions", []toolkit.UIAction{
			ui.Action("back", "Back", ui.ActionOptions{Icon: "chevron.left"}),
			archiveAction,
			ui.Action("snooze_1h", "Snooze 1h", ui.ActionOptions{Icon: "bell.slash"}),
			ui.Action("refresh", "Refresh", ui.ActionOptions{Icon: "arrow.clockwise"}),
			ui.Action("open_courier", "Open", ui.ActionOptions{Icon: "arrow.up.forward.app"}),
			ui.Action("pop_out", "Pop Out", ui.ActionOptions{Icon: "macwindow"}),
		})...)
	}
	header = append(header, ui.Row(title, ui.RowOptions{
		Subtitle: meta,
		Icon:     networkIcon(network),
	}))

	limit := pinnedInlineMessages
	if window {
		limit = pinnedWindowMessages
	}
	visible := st.messages
	if len(visible) > limit {
		visible = visible[len(visible)-limit:]
	}
	var blocks []toolkit.UIBlock
	// Older messages are fetched into the list, so the button is only useful once all that is held is shown.
	if st.hasMore && st.oldestCursor != "" && len(visible) == len(st.messages) {
		blocks = append(blocks, ui.Button("load_earlier", "Load older messages", ui.ButtonOptions{Style: ui.Plain}))
	}
	if len(visible) == 0 {
		blocks = append(blocks, ui.Text("No messages in this conversation yet.", ui.TextOptions{Style: ui.Secondary}))
	} else {
		blocks = append(blocks, st.messageBlocks(app, visible)...)
	}

	footer := st.appendBannerBlocks(nil)
	placeholder := "Reply..."
	if window {
		placeholder = "Write a reply..."
	}
	footer = append(footer, st.composerField(app, "reply", placeholder, ""))

	tree := ui.Tree(blocks...)
	if st.scrollBottom && app.Supports(toolkit.FeatureComposer) {
		tree = ui.TreeAtBottom(blocks...)
	}
	return ui.Pinned(tree, header, footer)
}
