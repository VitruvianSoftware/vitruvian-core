// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package actions

import (
	"context"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/silence"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/store"
)

// Silenced says whether the other person of the one-to-one chat roomID has their notifications silenced now, for
// the notice above the composer. Only Slack can say (internal/silence); for every other network, a group, a chat
// whose network isn't connected, or a lookup that fails (or was refused a moment ago), Known is false: the app shows nothing then. An unknown chat
// is store.ErrNotFound.
func (a *Actions) Silenced(ctx context.Context, roomID string) (silence.Status, error) {
	room, ok, err := a.s.GetRoom(ctx, roomID)
	if err != nil {
		return silence.Status{}, err
	}
	if !ok {
		return silence.Status{}, store.ErrNotFound
	}
	if !room.IsDirect {
		return silence.Status{}, nil
	}
	portal, login := a.portalAndLogin(ctx, roomID)
	if portal == nil || login == nil {
		return silence.Status{}, nil
	}
	st, err := silence.Of(ctx, login.Client, portal)
	if err != nil {
		return silence.Status{}, nil // a failed lookup is no answer, and no error for the person
	}
	return st, nil
}
