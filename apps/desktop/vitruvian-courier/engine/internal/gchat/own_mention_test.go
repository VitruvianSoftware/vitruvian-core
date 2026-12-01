// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package gchat

import (
	"context"
	"testing"

	"github.com/stretchr/testify/require"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/gchat/pb"
)

// What accounts.list reports as the login's own mention IDs is what an inbound message that mentions that user writes
// into m.mentions: the app compares the two, so they must be one ID.
func TestOwnMentionUserIDsAreWhatInboundMentionsWrite(t *testing.T) {
	ctx := context.Background()
	h, ul, client := setupLoggedInGChatTestEnv(t, nil)
	createTestSpacePortal(t, ctx, h, ul, "space_mentions")
	own := ParseUserLoginID(ul.ID)
	require.NotEmpty(t, own)

	text := "@Ada hello"
	msg := buildSyntheticMessageProto(pb.SpaceGroupID("space_mentions"), "topic_1", "msg_1", "112233445566778899002", text,
		1710000100000000, "", 0, 0)
	msg.Annotations = append(msg.Annotations, &pb.Annotation{
		Type:       pb.AnnotationType_USER_MENTION.Enum(),
		StartIndex: pb.Int32(0),
		Length:     pb.Int32(4),
		Metadata: &pb.Annotation_UserMentionMetadata{UserMentionMetadata: &pb.UserMentionMetadata{
			Id:          pb.HumanUserID(own),
			Type:        pb.UserMentionMetadata_MENTION.Enum(),
			DisplayName: pb.String("Ada"),
		}},
	})
	conv, err := client.convertParsedMessage(ctx, parseMessageFromProto(msg))
	require.NoError(t, err)
	require.Len(t, conv.Parts, 1)
	mentions := conv.Parts[0].Content.Mentions
	require.NotNil(t, mentions, "the message mentions someone")
	require.Equal(t, client.OwnMentionUserIDs(), mentions.UserIDs,
		"the ID the engine reports for the login's own user is the one the mention carries")
	require.Equal(t, MentionUserID(own), mentions.UserIDs[0])

	// Someone else's mention is not the login's own.
	other := buildSyntheticMessageProto(pb.SpaceGroupID("space_mentions"), "topic_1", "msg_2", "112233445566778899002", text,
		1710000200000000, "", 0, 0)
	other.Annotations = append(other.Annotations, &pb.Annotation{
		Type:       pb.AnnotationType_USER_MENTION.Enum(),
		StartIndex: pb.Int32(0),
		Length:     pb.Int32(4),
		Metadata: &pb.Annotation_UserMentionMetadata{UserMentionMetadata: &pb.UserMentionMetadata{
			Id:   pb.HumanUserID("112233445566778899009"),
			Type: pb.UserMentionMetadata_MENTION.Enum(),
		}},
	})
	conv, err = client.convertParsedMessage(ctx, parseMessageFromProto(other))
	require.NoError(t, err)
	require.NotContains(t, conv.Parts[0].Content.Mentions.UserIDs, client.OwnMentionUserIDs()[0])
}
