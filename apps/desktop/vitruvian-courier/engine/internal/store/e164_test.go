// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package store

import (
	"context"
	"testing"

	"github.com/stretchr/testify/require"
)

// An account's own number may be written without its country code. Its own chat's ghost has the full one.
func TestKnownE164GivesANationalNumberItsCountryCode(t *testing.T) {
	ctx := context.Background()
	s := open(t)
	put := func(user string, ids ...string) {
		require.NoError(t, s.UpsertProfile(ctx, Profile{UserID: user, DisplayName: "x", Identifiers: ids}))
	}
	put("@gmessages_1.1:courier.local", "tel:+15550100199")
	put("@gmessages_1.2:courier.local", "tel:+442079460958", "tel:12345")
	put("@whatsapp_999:courier.local", "tel:+49301234567") // another network's people don't count

	got, ok, err := s.KnownE164(ctx, "gmessages", "5550100199")
	require.NoError(t, err)
	require.True(t, ok)
	require.Equal(t, "+15550100199", got)

	_, ok, err = s.KnownE164(ctx, "gmessages", "301234567")
	require.NoError(t, err)
	require.False(t, ok, "only the network asked about")

	_, ok, err = s.KnownE164(ctx, "gmessages", "0100199")
	require.NoError(t, err)
	require.False(t, ok, "a longer code than a country code's three digits is no match")

	_, ok, err = s.KnownE164(ctx, "gmessages", "not digits")
	require.NoError(t, err)
	require.False(t, ok)

	put("@gmessages_1.3:courier.local", "tel:+995550100199")
	_, ok, err = s.KnownE164(ctx, "gmessages", "5550100199")
	require.NoError(t, err)
	require.False(t, ok, "two different country codes: not known")
}
