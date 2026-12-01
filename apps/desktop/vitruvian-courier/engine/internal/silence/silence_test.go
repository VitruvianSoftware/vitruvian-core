// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package silence

import (
	"context"
	"errors"
	"testing"
	"time"

	"github.com/stretchr/testify/require"
	"maunium.net/go/mautrix/bridgev2"
	"maunium.net/go/mautrix/bridgev2/database"
)

var noon = time.Unix(1_800_000_000, 0)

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

func TestSlackAsksForTheOtherPersonsSlackUser(t *testing.T) {
	end := noon.Add(time.Hour).Unix()
	var asked string
	st, err := slackOf(context.Background(), "t0123abc-u0456def", func(_ context.Context, user string) (DND, error) {
		asked = user
		return DND{Enabled: true, StartUnix: noon.Add(-time.Minute).Unix(), EndUnix: end}, nil
	}, noon)
	require.NoError(t, err)
	require.Equal(t, "U0456DEF", asked, "the bridge's ghost id is turned back into Slack's user id")
	require.True(t, st.Known && st.Silenced)
	require.Equal(t, end, st.Until.Unix())
}

func TestSlackWithAnIdItCannotReadOrAFailedLookupIsNotKnown(t *testing.T) {
	st, err := slackOf(context.Background(), "garbage", func(context.Context, string) (DND, error) {
		t.Fatal("must not ask Slack about an id it cannot read")
		return DND{}, nil
	}, noon)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)

	st, err = slackOf(context.Background(), "t1-u2", func(context.Context, string) (DND, error) { return DND{}, errors.New("ratelimited") }, noon)
	require.Error(t, err)
	require.Equal(t, Status{}, st, "a failed lookup says nothing, never 'not silenced'")
}

type otherNetwork struct{ bridgev2.NetworkAPI }

func TestOtherNetworksAreNeverKnown(t *testing.T) {
	dm := &bridgev2.Portal{Portal: &database.Portal{RoomType: database.RoomTypeDM, OtherUserID: "someone"}}
	st, err := Of(context.Background(), otherNetwork{}, dm, noon)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)

	st, err = Of(context.Background(), nil, dm, noon)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)

	group := &bridgev2.Portal{Portal: &database.Portal{RoomType: database.RoomTypeGroupDM}}
	st, err = Of(context.Background(), otherNetwork{}, group, noon)
	require.NoError(t, err)
	require.Equal(t, Status{}, st)
}
