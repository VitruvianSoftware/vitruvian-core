// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

// Package silence says whether the other person in a one-to-one chat has their notifications silenced right now,
// for the notice above the composer ("Ana has notifications silenced"). Only a network that tells us gets an answer:
//
//   - Slack: dnd.info for the other person. mautrix-slack never asks for it, but the login's slack client is the
//     bridge's own, so the engine asks through it. The answer is the person's Do Not Disturb window (a schedule or a
//     snooze): silenced while now is inside [next_dnd_start_ts, next_dnd_end_ts] and dnd_enabled is true.
//   - Every other network: nothing. WhatsApp, Telegram, Signal, Google Messages, Google Voice, Google Chat,
//     Facebook Messenger, Instagram, X, LinkedIn and Bluesky carry no do-not-disturb state of another person
//     through their bridges; mautrix-discord does not track presences (TrackPresences is off); iMessage's Focus
//     status is not in chat.db. They answer Known false, and the app shows nothing.
package silence

import (
	"context"
	"time"

	"maunium.net/go/mautrix/bridgev2"
	"maunium.net/go/mautrix/bridgev2/database"
	"maunium.net/go/mautrix/bridgev2/networkid"

	slackconn "go.mau.fi/mautrix-slack/pkg/connector"
	"go.mau.fi/mautrix-slack/pkg/slackid"
)

// Status is what is known of the other person's notifications.
type Status struct {
	// Known is whether the network said at all. False for every network without the data, and for a chat that is not
	// one-to-one.
	Known bool
	// Silenced is whether they are silenced now. Meaningful only when Known.
	Silenced bool
	// Until is when the silence ends; the zero time when Silenced is false or the network gave no end.
	Until time.Time
}

// DND is one person's Do Not Disturb as a network reports it: whether it is on, and the start and end (Unix seconds)
// of the window it covers now or next.
type DND struct {
	Enabled   bool
	StartUnix int64
	EndUnix   int64
}

// FromDND reads a Do Not Disturb report at now. A person is silenced when it is on and now is inside its window; a
// window that has no end yet (end 0) is not one.
func FromDND(d DND, now time.Time) Status {
	st := Status{Known: true}
	if !d.Enabled || d.EndUnix <= 0 {
		return st
	}
	n := now.Unix()
	if d.StartUnix <= n && n < d.EndUnix {
		st.Silenced = true
		st.Until = time.Unix(d.EndUnix, 0)
	}
	return st
}

// Of says whether the other person of portal's one-to-one chat is silenced, asking the chat's network client api.
// Known is false when the network can't tell, the chat is not one-to-one, or the answer could not be read; an error
// is only a failed lookup the caller may log (it is never shown).
func Of(ctx context.Context, api bridgev2.NetworkAPI, portal *bridgev2.Portal, now time.Time) (Status, error) {
	if api == nil || portal == nil || portal.RoomType != database.RoomTypeDM || portal.OtherUserID == "" {
		return Status{}, nil
	}
	if c, ok := api.(*slackconn.SlackClient); ok && c.Client != nil {
		return slackOf(ctx, portal.OtherUserID, func(ctx context.Context, user string) (DND, error) {
			info, err := c.Client.GetDNDInfoContext(ctx, &user)
			if err != nil || info == nil {
				return DND{}, err
			}
			return DND{Enabled: info.Enabled, StartUnix: int64(info.NextStartTimestamp), EndUnix: int64(info.NextEndTimestamp)}, nil
		}, now)
	}
	return Status{}, nil
}

// slackOf asks lookup for the Slack user behind other (a bridge ghost ID: "team-user") and reads the answer.
func slackOf(ctx context.Context, other networkid.UserID, lookup func(context.Context, string) (DND, error), now time.Time) (Status, error) {
	_, user := slackid.ParseUserID(other)
	if user == "" {
		return Status{}, nil
	}
	d, err := lookup(ctx, user)
	if err != nil {
		return Status{}, err
	}
	return FromDND(d, now), nil
}
