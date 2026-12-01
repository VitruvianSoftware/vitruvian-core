// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package silence

import (
	"context"
	"errors"
	"net/url"
	"sync"
	"testing"
	"time"

	"github.com/stretchr/testify/require"
	"maunium.net/go/mautrix/bridgev2"
	"maunium.net/go/mautrix/bridgev2/database"
)

var noon = time.Unix(1_800_000_000, 0)

// clock is a time the test moves.
type clock struct {
	mu sync.Mutex
	t  time.Time
}

func (c *clock) now() time.Time {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.t
}

func (c *clock) advance(d time.Duration) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.t = c.t.Add(d)
}

// lookups is a fake dnd.info that counts its calls and answers what the test sets.
type lookups struct {
	calls []key
	dnd   DND
	err   error
}

func (l *lookups) lookup(_ context.Context, team, user string) (DND, error) {
	l.calls = append(l.calls, key{team, user})
	return l.dnd, l.err
}

func TestFromDNDIsSilencedOnlyInsideTheWindow(t *testing.T) {
	end := noon.Add(2 * time.Hour).Unix()
	cases := []struct {
		name string
		dnd  DND
		want Status
	}{
		{"inside the window", DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: end}, Status{Known: true, Silenced: true, Until: time.Unix(end, 0)}},
		{"window starts later", DND{Enabled: true, StartUnix: noon.Add(time.Hour).Unix(), EndUnix: end}, Status{Known: true}},
		{"window is over", DND{Enabled: true, StartUnix: noon.Add(-3 * time.Hour).Unix(), EndUnix: noon.Add(-time.Hour).Unix()}, Status{Known: true}},
		{"do not disturb is off", DND{Enabled: false, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: end}, Status{Known: true}},
		{"no end", DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix()}, Status{Known: true}},
	}
	for _, tc := range cases {
		require.Equal(t, tc.want, FromDND(tc.dnd, noon), tc.name)
	}
}

func TestASnoozeSilencesUntilItsEnd(t *testing.T) {
	snoozeEnd := noon.Add(30 * time.Minute).Unix()
	// A snooze with no schedule: silenced to its end.
	require.Equal(t, Status{Known: true, Silenced: true, Until: time.Unix(snoozeEnd, 0)},
		FromDND(DND{SnoozeEnabled: true, SnoozeEndUnix: snoozeEnd}, noon))
	// A snooze that has run out, or is not on: not silenced.
	require.Equal(t, Status{Known: true}, FromDND(DND{SnoozeEnabled: true, SnoozeEndUnix: noon.Add(-time.Minute).Unix()}, noon))
	require.Equal(t, Status{Known: true}, FromDND(DND{SnoozeEnabled: false, SnoozeEndUnix: snoozeEnd}, noon))
	// Both: the silence lasts to the later end.
	windowEnd := noon.Add(2 * time.Hour).Unix()
	both := DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: windowEnd, SnoozeEnabled: true, SnoozeEndUnix: snoozeEnd}
	require.Equal(t, time.Unix(windowEnd, 0), FromDND(both, noon).Until)
	both.SnoozeEndUnix = noon.Add(5 * time.Hour).Unix()
	require.Equal(t, time.Unix(both.SnoozeEndUnix, 0), FromDND(both, noon).Until)
	// A window that hasn't begun, with a snooze running: the snooze decides.
	later := DND{Enabled: true, StartUnix: noon.Add(time.Hour).Unix(), EndUnix: windowEnd, SnoozeEnabled: true, SnoozeEndUnix: snoozeEnd}
	require.Equal(t, time.Unix(snoozeEnd, 0), FromDND(later, noon).Until)
}

func TestManyAsksInFiveMinutesAreOneLookup(t *testing.T) {
	c, l := &clock{t: noon}, &lookups{dnd: DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: noon.Add(3 * time.Hour).Unix()}}
	cache := NewCache(c.now)
	for i := 0; i < 50; i++ {
		st, err := cache.Get(context.Background(), "T1", "U1", l.lookup)
		require.NoError(t, err)
		require.True(t, st.Known && st.Silenced)
		c.advance(5 * time.Second) // 50 asks span 4 minutes
	}
	require.Len(t, l.calls, 1, "a busy chat asks about one person once")
	require.Equal(t, []key{{"T1", "U1"}}, l.calls)
}

func TestItAsksAgainAfterFiveMinutes(t *testing.T) {
	c, l := &clock{t: noon}, &lookups{}
	cache := NewCache(c.now)
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	c.advance(RefreshEvery - time.Second)
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Len(t, l.calls, 1, "still inside the five minutes")
	c.advance(2 * time.Second)
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Len(t, l.calls, 2, "past them, it asks")
}

func TestItAsksAgainWhenTheWindowItSawHasEnded(t *testing.T) {
	c := &clock{t: noon}
	end := noon.Add(2 * time.Minute)
	l := &lookups{dnd: DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: end.Unix()}}
	cache := NewCache(c.now)
	st, _ := cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.True(t, st.Silenced)

	// Inside the window and inside five minutes: held, whatever the clock.
	c.advance(time.Minute)
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Len(t, l.calls, 1)

	// The window has ended (well before five minutes): Slack is asked, and says the next one.
	l.dnd = DND{Enabled: true, StartUnix: noon.Add(20 * time.Hour).Unix(), EndUnix: noon.Add(30 * time.Hour).Unix()}
	c.advance(90 * time.Second)
	st, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Len(t, l.calls, 2, "refetched once the cached end had passed")
	require.Equal(t, Status{Known: true}, st)

	// A window Slack keeps reporting as past is not asked about on every message.
	l.dnd = DND{Enabled: true, StartUnix: noon.Add(-5 * time.Hour).Unix(), EndUnix: noon.Add(-time.Hour).Unix()}
	c.advance(RefreshEvery) // let the held answer lapse
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	n := len(l.calls)
	for i := 0; i < 20; i++ {
		_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	}
	require.Equal(t, n, len(l.calls), "a stale window is asked again at most every ExpiryRefreshGap")
	c.advance(ExpiryRefreshGap)
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Equal(t, n+1, len(l.calls))
}

func TestAFailureIsUnknownAndNotRetriedForAMinute(t *testing.T) {
	c, l := &clock{t: noon}, &lookups{err: errors.New("ratelimited")}
	cache := NewCache(c.now)
	st, err := cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Error(t, err)
	require.Equal(t, Status{}, st, "a failed lookup says nothing, never 'not silenced'")
	for i := 0; i < 20; i++ {
		st, err = cache.Get(context.Background(), "T1", "U1", l.lookup)
		require.NoError(t, err, "inside the backoff it is quietly unknown")
		require.Equal(t, Status{}, st)
		c.advance(2 * time.Second)
	}
	require.Len(t, l.calls, 1, "a rate limit is not hammered")

	// After the minute it asks again, and a good answer clears the failure.
	c.advance(FailureBackoff)
	l.err, l.dnd = nil, DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: noon.Add(24 * time.Hour).Unix()}
	st, err = cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.NoError(t, err)
	require.True(t, st.Known && st.Silenced)
	require.Len(t, l.calls, 2)
}

func TestAFailureAfterAGoodAnswerDoesNotKeepShowingTheOldOne(t *testing.T) {
	c, l := &clock{t: noon}, &lookups{dnd: DND{Enabled: true, StartUnix: noon.Add(-time.Hour).Unix(), EndUnix: noon.Add(24 * time.Hour).Unix()}}
	cache := NewCache(c.now)
	_, _ = cache.Get(context.Background(), "T1", "U1", l.lookup)
	c.advance(RefreshEvery)
	l.err = errors.New("boom")
	st, _ := cache.Get(context.Background(), "T1", "U1", l.lookup)
	require.Equal(t, Status{}, st)
}

func TestEachPersonAndWorkspaceHasItsOwnAnswer(t *testing.T) {
	c, l := &clock{t: noon}, &lookups{}
	cache := NewCache(c.now)
	for _, k := range []key{{"T1", "U1"}, {"T1", "U2"}, {"T2", "U1"}, {"T1", "U1"}} {
		_, _ = cache.Get(context.Background(), k.team, k.user, l.lookup)
	}
	require.Equal(t, []key{{"T1", "U1"}, {"T1", "U2"}, {"T2", "U1"}}, l.calls)
}

func TestSlackAsksForTheOtherPersonsUserInTheLoginsWorkspace(t *testing.T) {
	c := &clock{t: noon}
	l := &lookups{dnd: DND{Enabled: true, StartUnix: noon.Add(-time.Minute).Unix(), EndUnix: noon.Add(time.Hour).Unix()}}
	st, err := slackOf(context.Background(), NewCache(c.now), "T0LOGIN", "t0123abc-u0456def", l.lookup)
	require.NoError(t, err)
	require.Equal(t, []key{{"T0LOGIN", "U0456DEF"}}, l.calls, "the ghost id becomes Slack's user id, with the login's team")
	require.True(t, st.Known && st.Silenced)
}

func TestSlackWithAnIdItCannotReadAsksNothing(t *testing.T) {
	l := &lookups{}
	st, err := slackOf(context.Background(), NewCache(time.Now), "T1", "garbage", l.lookup)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)
	require.Empty(t, l.calls)
}

func TestTheTeamGoesWithTheCallOnlyWhenKnown(t *testing.T) {
	v := url.Values{}
	teamParam("T0LOGIN")(&v)
	require.Equal(t, "T0LOGIN", v.Get("team_id"))
	v = url.Values{}
	teamParam("")(&v)
	require.Empty(t, v)
}

type otherNetwork struct{ bridgev2.NetworkAPI }

func TestOtherNetworksAreNeverKnown(t *testing.T) {
	dm := &bridgev2.Portal{Portal: &database.Portal{RoomType: database.RoomTypeDM, OtherUserID: "someone"}}
	st, err := Of(context.Background(), otherNetwork{}, dm)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)

	st, err = Of(context.Background(), nil, dm)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)

	group := &bridgev2.Portal{Portal: &database.Portal{RoomType: database.RoomTypeGroupDM}}
	st, err = Of(context.Background(), otherNetwork{}, group)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)
}
