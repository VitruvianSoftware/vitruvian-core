// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

// Package silence says whether the other person in a one-to-one chat has their notifications silenced right now,
// for the notice above the composer ("Ana has notifications silenced"). Only a network that tells us gets an answer:
//
//   - Slack: dnd.info for the other person. mautrix-slack never asks for it, but the login's slack client is the
//     bridge's own, so the engine asks through it, with the login's team ID (a workspace that was migrated refuses
//     the call without one). The answer is the person's Do Not Disturb window (a schedule) or a snooze: silenced
//     while now is inside [next_dnd_start_ts, next_dnd_end_ts] with dnd_enabled, or before snooze_endtime with
//     snooze_enabled. (Slack documents the snooze fields for the caller only; they are read whenever they come, and
//     a snooze of another person that Slack folds into the window is covered by the window.)
//   - Every other network: nothing. WhatsApp, Telegram, Signal, Google Messages, Google Voice, Google Chat,
//     Facebook Messenger, Instagram, X, LinkedIn and Bluesky carry no do-not-disturb state of another person
//     through their bridges; mautrix-discord does not track presences (TrackPresences is off); iMessage's Focus
//     status is not in chat.db. They answer Known false, and the app shows nothing.
//
// Slack rate-limits dnd.info, and a busy chat asks about the same person all day, so every answer goes through a
// Cache: one lookup per person per five minutes, again when the window it saw has passed, and a failed lookup is
// remembered for a minute so a rate limit is never hammered.
package silence

import (
	"context"
	"net/url"
	"sync"
	"time"

	"maunium.net/go/mautrix/bridgev2"
	"maunium.net/go/mautrix/bridgev2/database"
	"maunium.net/go/mautrix/bridgev2/networkid"

	slackconn "go.mau.fi/mautrix-slack/pkg/connector"
	"go.mau.fi/mautrix-slack/pkg/slackid"
)

// How long an answer is trusted, and what a failure and an ended window do to that.
const (
	// RefreshEvery is the longest a person's answer is reused.
	RefreshEvery = 5 * time.Minute
	// FailureBackoff is how long a failed lookup (an error, a rate limit) is remembered: nothing is asked again
	// meanwhile, and the person is unknown.
	FailureBackoff = time.Minute
	// ExpiryRefreshGap is the soonest a window that has ended is looked up again: the next one is only known to Slack,
	// but a window Slack keeps reporting as past must not be asked about on every message.
	ExpiryRefreshGap = 30 * time.Second
	// maxEntries bounds the cache: past it, it starts again.
	maxEntries = 2048
	// lookupTimeout bounds one dnd.info call.
	lookupTimeout = 10 * time.Second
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

// DND is one person's Do Not Disturb as a network reports it: whether it is on, the start and end (Unix seconds) of
// the window it covers now or next, and a snooze with its end.
type DND struct {
	Enabled       bool
	StartUnix     int64
	EndUnix       int64
	SnoozeEnabled bool
	SnoozeEndUnix int64
}

// windowEnd is the later of the report's two ends, 0 when it has none: when it has passed, the report is stale.
func (d DND) windowEnd() int64 {
	end := int64(0)
	if d.Enabled {
		end = d.EndUnix
	}
	if d.SnoozeEnabled && d.SnoozeEndUnix > end {
		end = d.SnoozeEndUnix
	}
	return end
}

// FromDND reads a Do Not Disturb report at now. A person is silenced while a snooze runs (it is on and its end is
// ahead) or while the window is: it is on and now is inside it. A window with no end is not one. When both hold, the
// silence lasts to the later end.
func FromDND(d DND, now time.Time) Status {
	st := Status{Known: true}
	n := now.Unix()
	var until int64
	if d.Enabled && d.EndUnix > 0 && d.StartUnix <= n && n < d.EndUnix {
		until = d.EndUnix
	}
	if d.SnoozeEnabled && n < d.SnoozeEndUnix && d.SnoozeEndUnix > until {
		until = d.SnoozeEndUnix
	}
	if until > 0 {
		st.Silenced = true
		st.Until = time.Unix(until, 0)
	}
	return st
}

// Lookup asks the network for one person's Do Not Disturb: team is the login's workspace, user the person.
type Lookup func(ctx context.Context, team, user string) (DND, error)

type key struct{ team, user string }

type entry struct {
	mu       sync.Mutex // one lookup per person at a time; others wait for it and use its answer
	dnd      DND
	have     bool
	fetched  time.Time
	failedAt time.Time
}

// Cache holds what was last learned of each person, so a busy chat doesn't turn into a stream of lookups.
type Cache struct {
	now func() time.Time
	mu  sync.Mutex
	m   map[key]*entry
}

// NewCache makes a cache on the clock now.
func NewCache(now func() time.Time) *Cache {
	return &Cache{now: now, m: map[key]*entry{}}
}

func (c *Cache) entry(k key) *entry {
	c.mu.Lock()
	defer c.mu.Unlock()
	if len(c.m) >= maxEntries {
		c.m = map[key]*entry{}
	}
	e := c.m[k]
	if e == nil {
		e = &entry{}
		c.m[k] = e
	}
	return e
}

// Get says whether user (of workspace team) is silenced now, asking lookup only when the answer held is older than
// RefreshEvery, or the window it saw has ended (and ExpiryRefreshGap has passed since), or none is held. A failed
// lookup gives Known false and the error, and is not retried for FailureBackoff.
func (c *Cache) Get(ctx context.Context, team, user string, lookup Lookup) (Status, error) {
	e := c.entry(key{team, user})
	e.mu.Lock()
	defer e.mu.Unlock()
	now := c.now()
	if !e.failedAt.IsZero() && now.Sub(e.failedAt) < FailureBackoff {
		return Status{}, nil // asked a moment ago and it failed: unknown, quietly
	}
	if e.have {
		age := now.Sub(e.fetched)
		end := e.dnd.windowEnd()
		ended := end > 0 && now.Unix() >= end && age >= ExpiryRefreshGap
		if age < RefreshEvery && !ended {
			return FromDND(e.dnd, now), nil
		}
	}
	d, err := lookup(ctx, team, user)
	if err != nil {
		e.have = false
		e.failedAt = now
		return Status{}, err
	}
	e.dnd, e.have, e.fetched, e.failedAt = d, true, now, time.Time{}
	return FromDND(d, now), nil
}

// shared is what the engine asks through.
var shared = NewCache(time.Now)

// Of says whether the other person of portal's one-to-one chat is silenced, asking the chat's network client api.
// Known is false when the network can't tell, the chat is not one-to-one, or the answer could not be had; an error is
// only a failed lookup the caller may log (it is never shown).
func Of(ctx context.Context, api bridgev2.NetworkAPI, portal *bridgev2.Portal) (Status, error) {
	if api == nil || portal == nil || portal.RoomType != database.RoomTypeDM || portal.OtherUserID == "" {
		return Status{}, nil
	}
	c, ok := api.(*slackconn.SlackClient)
	if !ok || c.Client == nil {
		return Status{}, nil
	}
	return slackOf(ctx, shared, c.TeamID, portal.OtherUserID, func(ctx context.Context, team, user string) (DND, error) {
		ctx, cancel := context.WithTimeout(ctx, lookupTimeout)
		defer cancel()
		info, err := c.Client.GetDNDInfoContext(ctx, &user, teamParam(team))
		if err != nil || info == nil {
			return DND{}, err
		}
		return DND{
			Enabled: info.Enabled, StartUnix: int64(info.NextStartTimestamp), EndUnix: int64(info.NextEndTimestamp),
			SnoozeEnabled: info.SnoozeEnabled, SnoozeEndUnix: int64(info.SnoozeEndTime),
		}, nil
	})
}

// teamParam adds the login's workspace to a Slack call as team_id, which a migrated workspace requires (a func of
// this shape is slack.ParamOption). With no team it adds nothing.
func teamParam(team string) func(*url.Values) {
	return func(v *url.Values) {
		if team != "" {
			v.Set("team_id", team)
		}
	}
}

// slackOf asks cache (and, if it must, lookup) for the Slack user behind other (a bridge ghost ID: "team-user"),
// in the login's workspace team.
func slackOf(ctx context.Context, cache *Cache, team string, other networkid.UserID, lookup Lookup) (Status, error) {
	_, user := slackid.ParseUserID(other)
	if user == "" {
		return Status{}, nil
	}
	return cache.Get(ctx, team, user, lookup)
}
