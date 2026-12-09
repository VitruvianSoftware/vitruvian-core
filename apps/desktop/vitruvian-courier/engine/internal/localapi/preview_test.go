// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package localapi

import (
	"strings"
	"testing"

	"github.com/stretchr/testify/require"
)

func TestRowPreview(t *testing.T) {
	long := strings.Repeat("a", maxChatPreviewRunes+30)
	for name, tc := range map[string]struct {
		row  wireRow
		want string
	}{
		"nothing readable yet":      {wireRow{}, ""},
		"plain text":                {wireRow{IsDirect: true, Preview: "see you at 5"}, "see you at 5"},
		"mine":                      {wireRow{IsDirect: true, Preview: "on my way", PreviewMine: true}, "You: on my way"},
		"group names its sender":    {wireRow{Preview: "lunch?", PreviewSenderName: " Ana "}, "Ana: lunch?"},
		"direct skips the sender":   {wireRow{IsDirect: true, Preview: "hi", PreviewSenderName: "Ana"}, "hi"},
		"one line":                  {wireRow{IsDirect: true, Preview: "a\n\n b\t c"}, "a b c"},
		"photo with no caption":     {wireRow{IsDirect: true, PreviewKind: "image"}, "Photo"},
		"photo with a caption":      {wireRow{IsDirect: true, PreviewKind: "image", Preview: "the view"}, "the view"},
		"mine, no text":             {wireRow{IsDirect: true, PreviewKind: "file", PreviewMine: true}, "You: File"},
		"unknown kind, no text":     {wireRow{IsDirect: true, PreviewKind: "mystery"}, ""},
		"long text is cut at a cap": {wireRow{IsDirect: true, Preview: long}, strings.Repeat("a", maxChatPreviewRunes) + "…"},
	} {
		t.Run(name, func(t *testing.T) {
			require.Equal(t, tc.want, rowPreview(tc.row))
		})
	}
}
