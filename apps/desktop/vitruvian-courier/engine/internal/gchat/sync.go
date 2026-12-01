// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-only

package gchat

import (
	"cmp"
	"context"
	"fmt"
	"slices"
	"strings"
	"sync"
	"time"

	"github.com/rs/zerolog"
	"maunium.net/go/mautrix/bridgev2"
	"maunium.net/go/mautrix/bridgev2/database"
	"maunium.net/go/mautrix/bridgev2/networkid"
	"maunium.net/go/mautrix/bridgev2/simplevent"
	"maunium.net/go/mautrix/event"
	"maunium.net/go/mautrix/id"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/gchat/pb"
)

const (
	worldSectionPageSize      = 999
	defaultTopicsPageSize     = 30
	typingNotificationTimeout = 6 * time.Second
	initialChatSyncCap        = 30
)

// MakeDMPortalID encodes a 1:1 DM or Group DM ID into a networkid.PortalID ("dm:" + dmID).
func MakeDMPortalID(dmID string) networkid.PortalID {
	return networkid.PortalID("dm:" + dmID)
}

// MakeSpacePortalID encodes a named Space ID into a networkid.PortalID ("space:" + spaceID).
func MakeSpacePortalID(spaceID string) networkid.PortalID {
	return networkid.PortalID("space:" + spaceID)
}

// ParsePortalID splits a Google Chat PortalID ("dm:<id>" or "space:<id>") into isDM and rawID.
func ParsePortalID(portalID networkid.PortalID) (isDM bool, rawID string, err error) {
	s := string(portalID)
	if strings.HasPrefix(s, "dm:") {
		raw := strings.TrimPrefix(s, "dm:")
		if raw == "" {
			return false, "", fmt.Errorf("empty dm portal id %q", portalID)
		}
		return true, raw, nil
	}
	if strings.HasPrefix(s, "space:") {
		raw := strings.TrimPrefix(s, "space:")
		if raw == "" {
			return false, "", fmt.Errorf("empty space portal id %q", portalID)
		}
		return false, raw, nil
	}
	return false, "", fmt.Errorf("invalid gchat portal id %q", portalID)
}

// MakeMessageID encodes msgParentID and msgID into networkid.MessageID(msgParentID + "/" + msgID).
func MakeMessageID(msgParentID, msgID string) networkid.MessageID {
	if msgParentID == "" {
		return networkid.MessageID(msgID)
	}
	return networkid.MessageID(msgParentID + "/" + msgID)
}

// MakeThreadRootID encodes a topicID into networkid.MessageID(topicID + "/" + topicID).
func MakeThreadRootID(topicID string) networkid.MessageID {
	return networkid.MessageID(topicID + "/" + topicID)
}

// threadRootOf is the thread a message is a reply in, and whether it is one. Google Chat files every message under a
// topic: the message that starts it (in a DM, a flat space or a threaded one) is the topic's head, with a message_id
// equal to the topic_id, and only the others are replies in its thread. A head is never a reply in its own thread, so
// DMs and flat spaces, where every top-level message heads its own topic, stay flat.
func threadRootOf(topicID, msgID string) (networkid.MessageID, bool) {
	if topicID == "" || msgID == "" || topicID == msgID {
		return "", false
	}
	return MakeThreadRootID(topicID), true
}

// ParseMessageID splits a networkid.MessageID ("topicID/msgID" or "msgID") into topicID and msgID.
func ParseMessageID(id networkid.MessageID) (topicID, msgID string) {
	s := string(id)
	if before, after, ok := strings.Cut(s, "/"); ok {
		return before, after
	}
	return "", s
}

// MentionUserID is the user ID an inbound message's m.mentions names for the Google Chat user with this Gaia ID.
func MentionUserID(gaiaID string) id.UserID {
	return id.UserID(fmt.Sprintf("@gchat_%s:courier.local", gaiaID))
}

// OwnMentionUserIDs are the user IDs m.mentions carries when a message mentions this login's own user: what
// accounts.list reports as the login's own_mention_ids, written by the same function as the mentions themselves.
func (c *Client) OwnMentionUserIDs() []id.UserID {
	if c.UserLogin == nil {
		return nil
	}
	gaiaID := ParseUserLoginID(c.UserLogin.ID)
	if gaiaID == "" {
		return nil
	}
	return []id.UserID{MentionUserID(gaiaID)}
}

// MakeUserID encodes a Gaia ID into networkid.UserID(gaiaID).
func MakeUserID(gaiaID string) networkid.UserID {
	return networkid.UserID(gaiaID)
}

var _ bridgev2.BackfillingNetworkAPI = (*Client)(nil)

type parsedWorldItem struct {
	isDM               bool
	rawID              string
	hasGroupID         bool
	groupRevision      int64
	sortTimestamp      int64
	hideTimestamp      int64
	blocked            bool
	membershipState    pb.MembershipState
	hasMembershipState bool
	roomName           string
	hasRoomName        bool
	topicThreaded      bool
	flatThreadsEnabled bool
	memberUserIDs      []string // everyone the item lists, apps included
	appUserIDs         []string // which of memberUserIDs are Google Chat apps, not people (members.go)
}

func parseWorldItemLiteFromProto(w *pb.WorldItemLite) parsedWorldItem {
	var item parsedWorldItem
	if w == nil {
		return item
	}
	var roster memberRoster

	if rawID, isDM, ok := pb.GroupIDToParts(w.GetGroupId()); ok {
		item.isDM = isDM
		item.rawID = rawID
		item.hasGroupID = true
	}
	item.groupRevision = w.GetGroupRevision().GetTimestamp()
	item.sortTimestamp = w.GetSortTimestamp()

	if rs := w.GetReadState(); rs != nil {
		item.hideTimestamp = rs.GetHideTimestamp()
		item.blocked = rs.GetBlocked()
		if rs.MembershipState != nil {
			item.membershipState = rs.GetMembershipState()
			item.hasMembershipState = true
		}
		for _, u := range rs.GetJoinedUsers() {
			roster.add(u)
		}
	}
	if roomName := strings.TrimSpace(w.GetRoomName()); roomName != "" {
		item.roomName = roomName
		item.hasRoomName = true
	}
	if dm := w.GetDmMembers(); dm != nil {
		for _, u := range dm.GetMembers() {
			roster.add(u)
		}
		for _, m := range dm.GetMemberships() {
			roster.add(m.GetUserId())
		}
	}
	if w.GetThreadedGroup() != nil {
		item.topicThreaded = true
	}
	if w.GetFlatThreadsEnabled() {
		item.flatThreadsEnabled = true
	}
	item.memberUserIDs = roster.ids
	item.appUserIDs = roster.appIDs()
	return item
}

func derivePeerUserID(memberIDs []string, ownUserID networkid.UserID) networkid.UserID {
	others := otherMemberIDs(memberIDs, ownUserID)
	if len(others) == 1 {
		return others[0]
	}
	if len(others) == 0 && len(memberIDs) == 1 && strings.TrimSpace(memberIDs[0]) != "" {
		return MakeUserID(strings.TrimSpace(memberIDs[0]))
	}
	return ""
}

// syncWorld fetches the user's conversation list via POST /u/0/api/paginated_world,
// filtering out blocked, hidden, and non-joined conversations, sorting by sort_timestamp
// descending, capping at 30 conversations, and storing user_revision on UserLoginMetadata
// separately from each portal's group_revision.
func (c *Client) syncWorld(ctx context.Context) error {
	c.syncMu.Lock()
	defer c.syncMu.Unlock()

	reqBytes, err := pb.Marshal(&pb.PaginatedWorldRequest{
		WorldSectionRequests: []*pb.WorldSectionRequest{
			{PageSize: pb.Int32(worldSectionPageSize)},
		},
		FetchOptions: []pb.PaginatedWorldRequest_FetchOptions{
			pb.PaginatedWorldRequest_EXCLUDE_GROUP_LITE,
			pb.PaginatedWorldRequest_FETCH_SPACE_INTEGRATION_PAYLOADS,
			pb.PaginatedWorldRequest_FETCH_GROUPS_D3_POLICIES,
		},
		FetchFromUserSpaces: pb.Bool(true),
	})
	if err != nil {
		return fmt.Errorf("marshal paginated_world request: %w", err)
	}

	respBytes, err := c.rpcCall(ctx, "paginated_world", reqBytes)
	if err != nil {
		return fmt.Errorf("paginated_world failed: %w", err)
	}

	var resp pb.PaginatedWorldResponse
	if err := pb.Unmarshal(respBytes, &resp); err != nil {
		return fmt.Errorf("decode paginated_world response: %w", err)
	}

	userRev := resp.GetUserRevision().GetTimestamp()
	var items []parsedWorldItem
	for _, sec := range resp.GetWorldSectionResponses() {
		for _, w := range sec.GetWorldItems() {
			items = append(items, parseWorldItemLiteFromProto(w))
		}
	}
	for _, w := range resp.GetWorldItems() {
		items = append(items, parseWorldItemLiteFromProto(w))
	}

	if userRev > 0 {
		if err := c.advanceUserRevision(ctx, userRev); err != nil {
			return err
		}
	}

	// Filter out blocked, hidden, and non-joined conversations, then sort by sort_timestamp descending
	// and apply the 30-room initial sync cap (matching planChatSync in ref/pkg/connector/sync.go:35-51).
	filtered := make([]parsedWorldItem, 0, len(items))
	for _, item := range items {
		if !item.hasGroupID || item.rawID == "" {
			continue
		}
		if item.blocked || item.hideTimestamp > 0 || item.membershipState != pb.MembershipState_MEMBER_JOINED {
			continue
		}
		filtered = append(filtered, item)
	}
	slices.SortStableFunc(filtered, func(a, b parsedWorldItem) int {
		return cmp.Compare(b.sortTimestamp, a.sortTimestamp)
	})
	if len(filtered) > initialChatSyncCap {
		filtered = filtered[:initialChatSyncCap]
	}

	own := c.ownUserID()
	syncedPortals := make([]portalRefreshCandidate, 0, len(filtered))
	for _, item := range filtered {
		var portalID networkid.PortalID
		if item.isDM {
			portalID = MakeDMPortalID(item.rawID)
		} else {
			portalID = MakeSpacePortalID(item.rawID)
		}
		portal, err := c.UserLogin.Bridge.GetPortalByKey(ctx, networkid.PortalKey{
			ID:       portalID,
			Receiver: c.UserLogin.ID,
		})
		if err != nil {
			return fmt.Errorf("get portal %q: %w", portalID, err)
		}
		// Apps are listed with the people but are not members: the chat's members, its DM peer and its name come
		// from the people (members.go).
		var storedApps []string
		c.metaMu.Lock()
		if meta, ok := portal.Metadata.(*PortalMetadata); ok && meta != nil {
			storedApps = slices.Clone(meta.AppUserIDs)
		}
		c.metaMu.Unlock()
		appIDs := mergeAppIDs(storedApps, item.appUserIDs, item.memberUserIDs)
		visibleIDs := visibleMemberIDs(item.memberUserIDs, appIDs, own)
		if item.isDM {
			portal.RoomType = database.RoomTypeDM
			portal.OtherUserID = derivePeerUserID(visibleIDs, own)
		} else {
			portal.RoomType = database.RoomTypeDefault
			if isPlaceholderChatName(portal.ID, portal.Name) {
				portal.Name = ""
				portal.NameSet = false
			}
			if item.hasRoomName && !isPlaceholderChatName(portal.ID, item.roomName) {
				portal.Name = item.roomName
				portal.NameSet = true
			}
		}
		storedNameBeforeResync := portal.Name
		c.metaMu.Lock()
		meta, ok := portal.Metadata.(*PortalMetadata)
		if !ok || meta == nil {
			meta = &PortalMetadata{}
			portal.Metadata = meta
		}
		meta.TopicThreaded = item.topicThreaded
		meta.ThreadsEnabled = item.topicThreaded || item.flatThreadsEnabled
		if len(item.memberUserIDs) > 0 {
			meta.MemberUserIDs = slices.Clone(item.memberUserIDs)
			meta.AppUserIDs = appIDs
		}
		if item.hasRoomName && !isPlaceholderChatName(portal.ID, item.roomName) {
			meta.NameFromGoogle = true
		}
		if item.groupRevision > meta.GroupRevision {
			meta.GroupRevision = item.groupRevision
			meta.Revision = item.groupRevision
		}
		saveErr := portal.Save(ctx)
		c.metaMu.Unlock()
		if saveErr != nil {
			return fmt.Errorf("save portal %q: %w", portalID, saveErr)
		}
		syncedPortals = append(syncedPortals, portalRefreshCandidate{
			portal:       portal,
			storedName:   storedNameBeforeResync,
			worldUnnamed: !item.hasRoomName || isPlaceholderChatName(portal.ID, item.roomName),
		})

		roomType := portal.RoomType
		chatInfo := &bridgev2.ChatInfo{
			Type:        &roomType,
			CanBackfill: true,
			Members:     c.buildChatMemberList(own, item.isDM, portal.OtherUserID, visibleIDs, false),
		}
		// Taking an app out of the room is a tidy-up, not something that happened in the chat: no "left" line.
		chatInfo.Members.ExcludeChangesFromTimeline = len(visibleIDs) < len(item.memberUserIDs)
		if item.hasRoomName && !isPlaceholderChatName(portal.ID, item.roomName) {
			roomName := item.roomName
			chatInfo.Name = &roomName
		}
		c.queueRemoteEvent(ctx, &simplevent.ChatResync{
			EventMeta: simplevent.EventMeta{
				Type:         bridgev2.RemoteEventChatResync,
				PortalKey:    portal.PortalKey,
				CreatePortal: true,
			},
			ChatInfo:        chatInfo,
			LatestMessageTS: time.UnixMicro(item.sortTimestamp),
		})
	}
	c.refreshUnnamedGroupPortals(ctx, syncedPortals)
	return nil
}

type portalRefreshCandidate struct {
	portal       *bridgev2.Portal
	storedName   string
	worldUnnamed bool // the world list gave the chat no room name this time
}

func (c *Client) isOneToOneDMPortal(portal *bridgev2.Portal, own networkid.UserID) bool {
	if portal == nil {
		return false
	}
	isDM, _, err := ParsePortalID(portal.ID)
	if err != nil || !isDM {
		return false
	}
	c.metaMu.Lock()
	var members []string
	if meta, ok := portal.Metadata.(*PortalMetadata); ok && meta != nil {
		members = visibleMemberIDs(slices.Clone(meta.MemberUserIDs), meta.AppUserIDs, own)
	}
	c.metaMu.Unlock()
	others := otherMemberIDs(members, own)
	if len(others) > 1 {
		return false
	}
	if len(others) == 1 || portal.OtherUserID != "" {
		return true
	}
	if len(members) == 1 && strings.TrimSpace(members[0]) != "" {
		return true
	}
	return false
}

// appRosterRetryAfter is how long a chat whose roster read failed is left alone before it is tried again.
const appRosterRetryAfter = 24 * time.Hour

// needsAppRosterCheck is whether portal has not had its roster read since apps were told apart from people:
// GetChatInfo reads it (get_group carries each member's type) and records the answer, so this is true once per chat.
// A group DM qualifies once it lists more than one other member. A space always qualifies: the world list carries
// no member list for a space (only a DM's), so there is nothing to count, and a space that Google Chat shows by its
// members' names (an unnamed one) is where an app ends up in the stored name.
func (c *Client) needsAppRosterCheck(portal *bridgev2.Portal, own networkid.UserID) bool {
	isDM, _, err := ParsePortalID(portal.ID)
	if err != nil {
		return false
	}
	c.metaMu.Lock()
	defer c.metaMu.Unlock()
	meta, ok := portal.Metadata.(*PortalMetadata)
	if ok && meta != nil {
		if meta.AppRosterChecked {
			return false
		}
		if meta.AppRosterAttemptedAt > 0 && time.Since(time.Unix(meta.AppRosterAttemptedAt, 0)) < appRosterRetryAfter {
			return false
		}
	}
	if !isDM {
		return true
	}
	if !ok || meta == nil {
		return false
	}
	return len(otherMemberIDs(meta.MemberUserIDs, own)) > 1
}

func (c *Client) refreshUnnamedGroupPortals(ctx context.Context, syncedPortals []portalRefreshCandidate) {
	if c.UserLogin == nil || c.UserLogin.Bridge == nil || ctx.Err() != nil {
		return
	}
	own := c.ownUserID()
	seen := make(map[networkid.PortalID]struct{}, len(syncedPortals))
	var candidates []*bridgev2.Portal
	worldUnnamed := make(map[networkid.PortalID]bool, len(syncedPortals))
	for _, cand := range syncedPortals {
		if cand.portal != nil && cand.worldUnnamed {
			worldUnnamed[cand.portal.ID] = true
		}
	}
	addCandidate := func(p *bridgev2.Portal, storedName string, fromWorld bool) {
		if p == nil {
			return
		}
		if _, dup := seen[p.ID]; dup {
			return
		}
		seen[p.ID] = struct{}{}
		// A chat that has never been read since apps were told apart is read once, named or not: it may list an app,
		// and the name this client composed for it may have the app's in it. A space's world item lists no members,
		// so a space is read whatever it lists.
		if fromWorld && c.needsAppRosterCheck(p, own) {
			candidates = append(candidates, p)
			return
		}
		if c.isOneToOneDMPortal(p, own) {
			return
		}
		stored := strings.TrimSpace(storedName)
		if stored != "" && stored != string(p.ID) && !isPlaceholderChatName(p.ID, stored) {
			return
		}
		candidates = append(candidates, p)
	}

	for _, cand := range syncedPortals {
		addCandidate(cand.portal, cand.storedName, true)
	}
	if c.UserLogin.Bridge.DB != nil && c.UserLogin.Bridge.DB.Database != nil {
		rows, err := c.UserLogin.Bridge.DB.Query(ctx, `SELECT id, name FROM portal WHERE bridge_id = $1 AND receiver = $2`, c.UserLogin.Bridge.ID, c.UserLogin.ID)
		if err == nil {
			type dbPortalRow struct {
				id   networkid.PortalID
				name string
			}
			var dbRows []dbPortalRow
			for rows.Next() {
				var idStr, nameStr string
				if err := rows.Scan(&idStr, &nameStr); err == nil && idStr != "" {
					dbRows = append(dbRows, dbPortalRow{id: networkid.PortalID(idStr), name: nameStr})
				}
			}
			_ = rows.Close()
			for _, row := range dbRows {
				if _, dup := seen[row.id]; dup {
					continue
				}
				p, err := c.UserLogin.Bridge.GetExistingPortalByKey(ctx, networkid.PortalKey{
					ID:       row.id,
					Receiver: c.UserLogin.ID,
				})
				if err == nil && p != nil {
					addCandidate(p, row.name, false)
				}
			}
		}
	}
	if len(candidates) == 0 {
		return
	}

	sem := make(chan struct{}, cap(userInfoLookupSem))
	var wg sync.WaitGroup
	for _, portal := range candidates {
		select {
		case sem <- struct{}{}:
		case <-ctx.Done():
			wg.Wait()
			return
		}
		wg.Add(1)
		go func(p *bridgev2.Portal) {
			defer wg.Done()
			defer func() { <-sem }()
			c.refreshPortalChatInfo(ctx, p, worldUnnamed[p.ID])
		}(portal)
	}
	wg.Wait()
}

func (c *Client) refreshPortalChatInfo(ctx context.Context, portal *bridgev2.Portal, worldUnnamed bool) {
	if portal == nil || c.UserLogin == nil || ctx.Err() != nil {
		return
	}
	before := c.portalAppRoster(portal)
	info, err := c.getChatInfo(ctx, portal, worldUnnamed)
	if err != nil || info == nil || ctx.Err() != nil {
		return
	}
	// GetChatInfo records which members are apps on the portal's metadata; keep that if it changed.
	after := c.portalAppRoster(portal)
	rosterChanged := before.checked != after.checked || before.nameFromGoogle != after.nameFromGoogle ||
		before.attemptedAt != after.attemptedAt ||
		!slices.Equal(before.apps, after.apps)
	c.ghostMu.Lock()
	defer c.ghostMu.Unlock()
	hadPlaceholder := portal.Name != "" && isPlaceholderChatName(portal.ID, portal.Name)
	if hadPlaceholder {
		portal.Name = ""
		portal.NameSet = false
	}
	portal.UpdateInfo(ctx, info, c.UserLogin, nil, time.Time{})
	if info.Name != nil && *info.Name != "" && portal.Name != *info.Name {
		portal.Name = *info.Name
		portal.NameSet = portal.MXID != ""
		_ = portal.Save(ctx)
	} else if (hadPlaceholder && info.Name == nil) || rosterChanged {
		_ = portal.Save(ctx)
	}
}

// knownAppIDsInGroup is the apps the chat's stored roster already names, for the events that do not carry the
// member's type.
func (c *Client) knownAppIDsInGroup(ctx context.Context, isDM bool, rawGroupID string) []string {
	if c.UserLogin == nil || c.UserLogin.Bridge == nil {
		return nil
	}
	portal, err := c.UserLogin.Bridge.GetExistingPortalByKey(ctx, c.portalKeyFromGroup(isDM, rawGroupID))
	if err != nil || portal == nil {
		return nil
	}
	return c.portalAppRoster(portal).apps
}

// isAppInGroup is whether u is an app: by its own type, or because the chat's stored roster names it as one.
func (c *Client) isAppInGroup(ctx context.Context, isDM bool, rawGroupID string, u *pb.UserId) bool {
	if isAppUser(u) {
		return true
	}
	id := strings.TrimSpace(u.GetId())
	return id != "" && slices.Contains(c.knownAppIDsInGroup(ctx, isDM, rawGroupID), id)
}

// appRosterState is what a portal's metadata remembers about its apps and its name.
type appRosterState struct {
	checked        bool
	apps           []string
	nameFromGoogle bool
	attemptedAt    int64
}

// portalAppRoster reads portal's appRosterState.
func (c *Client) portalAppRoster(portal *bridgev2.Portal) appRosterState {
	c.metaMu.Lock()
	defer c.metaMu.Unlock()
	if meta, ok := portal.Metadata.(*PortalMetadata); ok && meta != nil {
		return appRosterState{meta.AppRosterChecked, slices.Clone(meta.AppUserIDs), meta.NameFromGoogle, meta.AppRosterAttemptedAt}
	}
	return appRosterState{}
}

func (c *Client) advanceUserRevision(ctx context.Context, rev int64) error {
	if rev <= 0 || c.UserLogin == nil {
		return nil
	}
	c.metaMu.Lock()
	defer c.metaMu.Unlock()
	meta, ok := c.UserLogin.Metadata.(*UserLoginMetadata)
	if !ok || meta == nil {
		return nil
	}
	if rev <= meta.UserRevision {
		return nil
	}
	meta.UserRevision = rev
	return c.UserLogin.Save(ctx)
}

func (c *Client) advancePortalGroupRevision(ctx context.Context, portalKey networkid.PortalKey, rev int64) error {
	if rev <= 0 || c.UserLogin == nil || c.UserLogin.Bridge == nil {
		return nil
	}
	portal, err := c.UserLogin.Bridge.GetExistingPortalByKey(ctx, portalKey)
	if err != nil || portal == nil {
		return err
	}
	c.metaMu.Lock()
	defer c.metaMu.Unlock()
	meta, ok := portal.Metadata.(*PortalMetadata)
	if !ok || meta == nil {
		meta = &PortalMetadata{}
		portal.Metadata = meta
	}
	if rev <= meta.GroupRevision {
		return nil
	}
	meta.GroupRevision = rev
	meta.Revision = rev
	return portal.Save(ctx)
}

// recordOldestTopicSortTime keeps the minimum sort_time seen in the chat's list_topics answers in its portal
// metadata, so it survives a restart and is the cursor of the next backwards page.
func (c *Client) recordOldestTopicSortTime(ctx context.Context, portal *bridgev2.Portal, topics []*pb.Topic) {
	var lowest int64
	for _, t := range topics {
		if st := t.GetSortTime(); st > 0 && (lowest == 0 || st < lowest) {
			lowest = st
		}
	}
	if lowest == 0 || portal == nil {
		return
	}
	c.metaMu.Lock()
	defer c.metaMu.Unlock()
	meta, ok := portal.Metadata.(*PortalMetadata)
	if !ok || meta == nil {
		meta = &PortalMetadata{}
		portal.Metadata = meta
	}
	if meta.OldestTopicSortTime > 0 && lowest >= meta.OldestTopicSortTime {
		return
	}
	meta.OldestTopicSortTime = lowest
	if err := portal.Save(ctx); err != nil {
		zerolog.Ctx(ctx).Warn().Err(err).Msg("Google Chat: saving the oldest topic sort time failed")
	}
}

type parsedMessage struct {
	rawProto       []byte
	isDM           bool
	groupRawID     string
	hasGroupID     bool
	topicID        string
	messageID      string
	senderGaiaID   string
	createTimeUsec int64
	lastEditUsec   int64
	lastUpdateUsec int64
	localID        string
	replyTopicID   string
	replyMsgID     string
}

func extractMessageIDParts(mid *pb.MessageId) (isDM bool, groupRawID string, hasGroup bool, topicID, msgID string) {
	if mid == nil {
		return false, "", false, "", ""
	}
	msgID = mid.GetMessageId()
	if tid := mid.GetParentId().GetTopicId(); tid != nil {
		topicID = tid.GetTopicId()
		if raw, dm, ok := pb.GroupIDToParts(tid.GetGroupId()); ok {
			isDM = dm
			groupRawID = raw
			hasGroup = true
		}
	}
	return isDM, groupRawID, hasGroup, topicID, msgID
}

func parseMessageFromProto(m *pb.Message) parsedMessage {
	if m == nil {
		return parsedMessage{}
	}
	raw, _ := pb.Marshal(m)
	pm := parsedMessage{
		rawProto:       raw,
		senderGaiaID:   m.GetCreator().GetUserId().GetId(),
		createTimeUsec: m.GetCreateTime(),
		lastUpdateUsec: m.GetLastUpdateTime(),
		localID:        m.GetLocalId(),
		lastEditUsec:   m.GetLastEditTime(),
	}
	pm.isDM, pm.groupRawID, pm.hasGroupID, pm.topicID, pm.messageID = extractMessageIDParts(m.GetId())
	if rmid := m.GetReplyTo().GetId(); rmid != nil {
		_, _, _, pm.replyTopicID, pm.replyMsgID = extractMessageIDParts(rmid)
	}
	return pm
}

func parseMessageProto(raw []byte) parsedMessage {
	var m pb.Message
	if err := pb.Unmarshal(raw, &m); err != nil {
		return parsedMessage{rawProto: raw}
	}
	pm := parseMessageFromProto(&m)
	pm.rawProto = raw
	return pm
}

func (c *Client) convertParsedMessage(ctx context.Context, pm parsedMessage) (*bridgev2.ConvertedMessage, error) {
	conv, err := AnnotationsToHTML(pm.rawProto)
	if err != nil {
		return nil, err
	}
	content := &event.MessageEventContent{
		MsgType: event.MsgText,
		Body:    conv.Body,
	}
	if conv.FormattedBody != "" {
		content.Format = event.FormatHTML
		content.FormattedBody = conv.FormattedBody
	}
	if conv.MentionAll || len(conv.Mentions) > 0 {
		mentions := &event.Mentions{Room: conv.MentionAll}
		for _, gaiaID := range conv.Mentions {
			mentions.UserIDs = append(mentions.UserIDs, MentionUserID(gaiaID))
		}
		content.Mentions = mentions
	}
	// Google's own link cards (title, snippet, site, and picture fetched from Google's servers), so a link arrives with
	// a preview as in Google Chat itself.
	var rawMessage pb.Message
	if err := pb.Unmarshal(pm.rawProto, &rawMessage); err == nil {
		var roomID id.RoomID
		if messageHasLinkPreviewImage(&rawMessage) {
			roomID = c.resolvePortalMXID(ctx, pm)
		}
		if previews := c.linkPreviewsFromMessage(ctx, roomID, &rawMessage); len(previews) > 0 {
			content.BeeperLinkPreviews = previews
		}
	}

	mediaParts, err := c.extractInboundMediaParts(ctx, pm)
	if err != nil {
		return nil, err
	}
	var parts []*bridgev2.ConvertedMessagePart
	if conv.Body != "" || len(mediaParts) == 0 {
		parts = append(parts, &bridgev2.ConvertedMessagePart{
			ID:      networkid.PartID(""),
			Type:    event.EventMessage,
			Content: content,
			DBMetadata: &MessageMetadata{
				TopicID:          pm.topicID,
				CreateTimeMicros: pm.createTimeUsec,
				LastEditTime:     pm.lastEditUsec,
			},
		})
	}
	parts = append(parts, mediaParts...)

	cm := &bridgev2.ConvertedMessage{
		Parts: parts,
	}
	if threadRoot, ok := threadRootOf(pm.topicID, pm.messageID); ok {
		cm.ThreadRoot = &threadRoot
	}
	if pm.replyMsgID != "" {
		replyTopic := pm.replyTopicID
		if replyTopic == "" {
			replyTopic = pm.topicID
		}
		cm.ReplyTo = &networkid.MessageOptionalPartID{
			MessageID: MakeMessageID(replyTopic, pm.replyMsgID),
		}
	}
	return cm, nil
}

// readReceiptEvents is a read receipt for each reader in set, in the chat (isDM, rawGroupID): that person has read
// it up to their read time. A reader with no ID or no time says nothing. bridgev2 marks the newest message at or
// before that time read (handleRemoteReadReceipt), as their marker; mine is my own read (IsFromMe).
func (c *Client) readReceiptEvents(ctx context.Context, isDM bool, rawGroupID string, set *pb.ReadReceiptSet) []bridgev2.RemoteEvent {
	var out []bridgev2.RemoteEvent
	var knownApps []string
	if len(set.GetReadReceipts()) > 0 {
		knownApps = c.knownAppIDsInGroup(ctx, isDM, rawGroupID)
	}
	for _, rr := range set.GetReadReceipts() {
		readTimeMicros := rr.GetReadTimeMicros()
		readerGaiaID := rr.GetUser().GetUserId().GetId()
		if readerGaiaID == "" || readTimeMicros <= 0 {
			continue
		}
		// An app does not read a chat (members.go).
		if isAppUser(rr.GetUser().GetUserId()) || slices.Contains(knownApps, strings.TrimSpace(readerGaiaID)) {
			continue
		}
		senderID := MakeUserID(readerGaiaID)
		rt := time.UnixMicro(readTimeMicros)
		out = append(out, &simplevent.Receipt{
			EventMeta: simplevent.EventMeta{
				Type:      bridgev2.RemoteEventReadReceipt,
				PortalKey: c.portalKeyFromGroup(isDM, rawGroupID),
				Sender: bridgev2.EventSender{
					Sender:   senderID,
					IsFromMe: c.IsThisUser(ctx, senderID),
				},
				Timestamp: rt,
			},
			ReadUpTo: rt,
		})
	}
	return out
}

// queueReceiptsAfterCurrent queues the read receipts a chat's own answer carried (list_topics' and get_group's
// read_receipt_set: who has read how far, as of now), so the people who read it while Vitruvian Courier was away
// show as readers too. Before, only a live READ_RECEIPT_CHANGED moved a marker, so a read made while the stream
// was down never reached the chat, and my message there said "Sent" for good.
//
// They are called for while bridgev2 handles one of the chat's events (a backfill, a resync's chat info), and the
// host handles a portal's events one at a time (PortalEventBuffer 0: the portal's events lock), so they go from a
// goroutine of their own: each waits for the event under way to finish, by when the messages it stored are there
// for a receipt to land on.
func (c *Client) queueReceiptsAfterCurrent(ctx context.Context, evts []bridgev2.RemoteEvent) {
	if len(evts) == 0 || c.UserLogin == nil {
		return
	}
	ctx = context.WithoutCancel(ctx)
	go func() {
		for _, evt := range evts {
			c.executeRemoteEvent(ctx, evt)
		}
	}()
}

// listTopicsPageSize is the page size list_topics always asks for. chat.google.com sends 30, and Google answers
// HTTP 500 to some larger sizes (a Family space did, asked for the backfill's Count).
const listTopicsPageSize = defaultTopicsPageSize

// buildListTopicsRequest builds list_topics exactly as chat.google.com sends it when it opens a space and when
// it scrolls up (captured live, 2026-11): page_size_for_topics 30, fetch options READ_RECEIPTS, USER and 4, reply
// page sizes 1000 (unread) and 20 (read), the group, the user and group revisions we last saw, and field 11 = 2.
// olderThanMicros > 0 adds the paging cursor the website sends when scrolling up: the sort time of the oldest
// topic already loaded, so that Google answers the page of topics older than it.
//
// Which part of the old request (group_id and page size only, then 50 for DMs or Count for any chat) made Google
// answer HTTP 500 for some spaces could not be proved without live calls, so this takes the website's whole shape,
// which is known to work.
func buildListTopicsRequest(groupID *pb.GroupId, pageSize int, userRev, groupRev, olderThanMicros int64) *pb.ListTopicsRequest {
	req := &pb.ListTopicsRequest{
		GroupId:                  groupID,
		PageSizeForTopics:        pb.Int32(int32(pageSize)),
		PageSizeForUnreadReplies: pb.Int32(1000),
		PageSizeForReadReplies:   pb.Int32(20),
		FetchOptions:             []pb.ListTopicsRequest_FetchOptions{pb.ListTopicsRequest_READ_RECEIPTS, pb.ListTopicsRequest_USER, pb.ListTopicsRequest_FETCH_OPTION_4},
		Unknown_11:               pb.Int32(2),
	}
	if userRev > 0 {
		req.UserNotOlderThan = &pb.ReferenceRevision{Timestamp: pb.Int64(userRev)}
	}
	if groupRev > 0 {
		req.GroupNotOlderThan = &pb.ReferenceRevision{Timestamp: pb.Int64(groupRev)}
	}
	if olderThanMicros > 0 {
		req.OlderThanSortTime = &pb.TopicSortTimeCursor{Timestamp: pb.Int64(olderThanMicros)}
	}
	return req
}

// FetchMessages implements bridgev2.BackfillingNetworkAPI with one POST /u/0/api/list_topics for
// spaces and DMs alike, as the reference does (ref pkg/connector/backfill.go fetchTopicHeadMessages), with the
// request shaped like chat.google.com's own (buildListTopicsRequest).
//
// A backwards backfill (scroll-to-load older history) with an anchor sends the paging cursor: the oldest topic
// sort time (last activity) already returned for the chat, kept in the portal's metadata and recorded from every
// initial and backwards answer. Google returns the topics with an older sort time, so every message of them is
// older than what is loaded. A chat with no stored sort time falls back to the anchor's create time.
// HasMore is true when a backwards load got a full page of topics (an initial or forward fetch says false). ListTopicsResponse's contains_first_topic and
// contains_last_topic are not used: which end each names has not been proved.
//
// A forward backfill keeps only messages newer than the anchor, so a chat resync fills a gap without
// re-sending what is already stored. The topics' replies come from list_messages on each topic id
// (fetchTopicReplies), at most maxReplyTopicsPerFetch topics a call. History sync is strictly read-only
// (MarkRead: false).
func (c *Client) FetchMessages(ctx context.Context, fetchParams bridgev2.FetchMessagesParams) (*bridgev2.FetchMessagesResponse, error) {
	if fetchParams.Portal == nil {
		return nil, fmt.Errorf("FetchMessages called with nil portal")
	}
	isDM, rawID, err := ParsePortalID(fetchParams.Portal.ID)
	if err != nil {
		return nil, err
	}

	anchor := fetchParams.AnchorMessage
	var anchorMicros int64
	if anchor != nil {
		anchorMicros = anchor.Timestamp.UnixMicro()
	}

	// A backwards page is always 30 topics, whatever Count the host asks for: Google answers 500 to bigger pages.
	// A forward or initial fetch asks for min(Count, 30) topics, so a forward gap fill covers at most the 30 newest
	// topics: a gap with more active topics than that is not filled (unchanged from before; not in scope here).
	topicsPageSize := listTopicsPageSize
	if fetchParams.Forward || anchor == nil {
		if fetchParams.Count > 0 && fetchParams.Count < topicsPageSize {
			topicsPageSize = fetchParams.Count
		}
	}
	var groupRev, storedCursor int64
	if meta, ok := fetchParams.Portal.Metadata.(*PortalMetadata); ok && meta != nil {
		groupRev = meta.GroupRevision
		storedCursor = meta.OldestTopicSortTime
	}
	// The cursor is the oldest sort time already returned for this chat (what the website sends). Google filters
	// on sort_time, which can be later than a topic head's create time, so the anchor's create time is only the
	// fallback for a chat with no stored sort time (synced before it was recorded); it can skip a topic whose
	// head is older than the anchor but whose last reply is newer.
	var cursorMicros int64
	if !fetchParams.Forward && anchor != nil {
		cursorMicros = storedCursor
		if cursorMicros <= 0 {
			cursorMicros = anchorMicros
		}
	}
	groupID := pb.PartsToGroupID(rawID, isDM)
	reqBytes, err := pb.Marshal(buildListTopicsRequest(groupID, topicsPageSize, c.storedUserRevision(), groupRev, cursorMicros))
	if err != nil {
		return nil, fmt.Errorf("marshal list_topics request: %w", err)
	}

	respBytes, err := c.rpcCall(ctx, "list_topics", reqBytes)
	if err != nil {
		return nil, fmt.Errorf("list_topics failed: %w", err)
	}

	var resp pb.ListTopicsResponse
	if err := pb.Unmarshal(respBytes, &resp); err != nil {
		return nil, fmt.Errorf("decode list_topics response: %w", err)
	}
	if anchor == nil || !fetchParams.Forward {
		// A forward gap fill with an anchor drops the topics older than it, so it must not claim them as loaded.
		c.recordOldestTopicSortTime(ctx, fetchParams.Portal, resp.GetTopics())
	}
	hasMore := cursorMicros > 0 && len(resp.GetTopics()) >= topicsPageSize

	c.queueReceiptsAfterCurrent(ctx, c.readReceiptEvents(ctx, isDM, rawID, resp.GetReadReceiptSet()))

	var parsed []parsedMessage
	seen := make(map[networkid.MessageID]struct{})
	add := func(pm parsedMessage, topicFallbackID string) {
		if pm.topicID == "" {
			pm.topicID = topicFallbackID
		}
		id := MakeMessageID(pm.topicID, pm.messageID)
		if _, dup := seen[id]; dup {
			return
		}
		seen[id] = struct{}{}
		parsed = append(parsed, pm)
	}
	for _, topic := range resp.GetTopics() {
		topicFallbackID := topic.GetId().GetTopicId()
		for _, reply := range topic.GetReplies() {
			add(parseMessageFromProto(reply), topicFallbackID)
		}
	}
	for _, topicID := range topicsWithReplies(resp.GetTopics(), fetchParams.Forward, anchorMicros) {
		replies, err := c.fetchTopicReplies(ctx, groupID, topicID)
		if err != nil {
			// One topic's replies failing must not lose the heads, or the other topics' replies.
			zerolog.Ctx(ctx).Warn().Err(err).Str("topic_id", topicID).Msg("Google Chat: list_messages for thread replies failed")
			continue
		}
		for _, m := range replies {
			add(parseMessageFromProto(m), topicID)
		}
	}
	slices.SortStableFunc(parsed, func(a, b parsedMessage) int {
		if byTime := cmp.Compare(a.createTimeUsec, b.createTimeUsec); byTime != 0 {
			return byTime
		}
		return cmp.Compare(a.messageID, b.messageID)
	})

	backfillMsgs := make([]*bridgev2.BackfillMessage, 0, len(parsed))
	for _, pm := range parsed {
		if pm.messageID == "" {
			continue
		}
		msgID := MakeMessageID(pm.topicID, pm.messageID)
		if anchor != nil {
			// Drop the anchor itself, and whatever lies on the wrong side of it. Same-microsecond
			// siblings survive: dropping them with >= would lose distinct messages.
			if msgID == anchor.ID {
				continue
			}
			if fetchParams.Forward && pm.createTimeUsec < anchorMicros {
				continue
			}
			// Backwards: nothing newer than the cursor. A topic's messages are all older than its sort time, which is
			// older than the cursor, so a reply of a topic whose head is older than the anchor but which is newer than
			// the anchor itself is wanted (it is not stored yet); a message that is stored is dropped by its id.
			if !fetchParams.Forward && pm.createTimeUsec > cursorMicros {
				continue
			}
		}
		cm, err := c.convertParsedMessage(ctx, pm)
		if err != nil {
			return nil, err
		}
		senderID := MakeUserID(pm.senderGaiaID)
		backfillMsgs = append(backfillMsgs, &bridgev2.BackfillMessage{
			ConvertedMessage: cm,
			Sender: bridgev2.EventSender{
				Sender:   senderID,
				IsFromMe: c.IsThisUser(ctx, senderID),
			},
			ID:          msgID,
			Timestamp:   time.UnixMicro(pm.createTimeUsec),
			StreamOrder: pm.createTimeUsec,
		})
	}
	return &bridgev2.FetchMessagesResponse{
		Messages: backfillMsgs,
		HasMore:  hasMore,
		MarkRead: false,
		// A resync fetches the same topics again: drop whatever is already stored, by message id, so replies
		// and heads that arrived live or in an earlier backfill are not sent twice.
		AggressiveDeduplication: true,
	}, nil
}

const (
	// maxReplyTopicsPerFetch bounds the list_messages calls one backfill makes: the topics with the newest
	// replies first.
	maxReplyTopicsPerFetch = 10
	// repliesPageSize is how many messages one list_messages call asks for (list_messages has no cursor).
	repliesPageSize = 100
)

// topicReplyActivity is when a topic last had a reply, in microseconds (0 when Google sent no time), and whether
// it has any. list_topics without the replies page-size fields returns a topic's head, which carries
// last_reply_time, num_unread_replies and last_reply; the topic carries sort_time (its last activity) and
// contains_more_unread_replies. A reply that came along in the topic counts too.
func topicReplyActivity(topic *pb.Topic) (int64, bool) {
	topicID := topic.GetId().GetTopicId()
	msgs := topic.GetReplies()
	// The head is the message whose id is the topic's, else the first (a lone message is always the head).
	headIdx := 0
	for i, m := range msgs {
		if m.GetId().GetMessageId() == topicID {
			headIdx = i
			break
		}
	}
	var head *pb.Message
	var activity int64
	has := topic.GetContainsMoreUnreadReplies()
	for i, m := range msgs {
		if i == headIdx {
			head = m
			continue
		}
		has = true
		activity = max(activity, m.GetCreateTime())
	}
	created := head.GetCreateTime()
	if t := head.GetLastReplyTime(); t > created {
		has, activity = true, max(activity, t)
	}
	if t := head.GetLastReply().GetCreateTime(); t > created {
		has, activity = true, max(activity, t)
	}
	if head.GetNumUnreadReplies() > 0 {
		has = true
	}
	if t := topic.GetSortTime(); created > 0 && t > created {
		has, activity = true, max(activity, t)
	}
	return activity, has
}

// topicsWithReplies picks the topics whose replies a backfill should fetch, newest reply first, at most
// maxReplyTopicsPerFetch. A forward backfill skips topics whose last reply is known to be no newer than the anchor:
// those replies are already stored.
func topicsWithReplies(topics []*pb.Topic, forward bool, anchorMicros int64) []string {
	type cand struct {
		id       string
		activity int64
	}
	var cands []cand
	for _, topic := range topics {
		id := topic.GetId().GetTopicId()
		if id == "" {
			continue
		}
		activity, has := topicReplyActivity(topic)
		if !has {
			continue
		}
		if forward && anchorMicros > 0 && activity > 0 && activity <= anchorMicros {
			continue
		}
		cands = append(cands, cand{id, activity})
	}
	slices.SortStableFunc(cands, func(a, b cand) int { return cmp.Compare(b.activity, a.activity) })
	if len(cands) > maxReplyTopicsPerFetch {
		cands = cands[:maxReplyTopicsPerFetch]
	}
	out := make([]string, len(cands))
	for i, c := range cands {
		out[i] = c.id
	}
	return out
}

// fetchTopicReplies lists one topic's messages (its head and replies) with POST /u/0/api/list_messages, which takes
// the topic as its parent. It carries only parent_id and page_size.
func (c *Client) fetchTopicReplies(ctx context.Context, groupID *pb.GroupId, topicID string) ([]*pb.Message, error) {
	reqBytes, err := pb.Marshal(&pb.ListMessagesRequest{
		ParentId: buildMessageParentID(groupID, topicID),
		PageSize: pb.Int32(repliesPageSize),
	})
	if err != nil {
		return nil, fmt.Errorf("marshal list_messages request: %w", err)
	}
	respBytes, err := c.rpcCall(ctx, "list_messages", reqBytes)
	if err != nil {
		return nil, fmt.Errorf("list_messages failed: %w", err)
	}
	var resp pb.ListMessagesResponse
	if err := pb.Unmarshal(respBytes, &resp); err != nil {
		return nil, fmt.Errorf("decode list_messages response: %w", err)
	}
	return resp.GetMessages(), nil
}

func isCatchUpAborted(status pb.CatchUpResponse_ResponseStatus) bool {
	return status == pb.CatchUpResponse_ABORTED_CUTOFF_EXCEEDED ||
		status == pb.CatchUpResponse_ABORTED_CACHE_INVALIDATION ||
		status == pb.CatchUpResponse_ABORTED_FROM_REVISION_TOO_OLD
}

const catchUpMaxPages = 100

// catchUpAfterReconnect calls POST /u/0/api/catch_up_user with from_revision = UserLoginMetadata.UserRevision,
// follows PAGINATED responses up to catchUpMaxPages, translates and dispatches every returned Event,
// falls back to syncWorld when from_revision == 0 or CatchUpResponse.status is ABORTED_*, and advances
// user_revision only after all pages are processed without overwriting any portal's group_revision.
func (c *Client) catchUpAfterReconnect(ctx context.Context) error {
	fromRev := c.storedUserRevision()
	if fromRev <= 0 {
		return c.syncWorld(ctx)
	}
	return c.catchUpUserFrom(ctx, fromRev)
}

// storedUserRevision is the catch_up_user watermark saved on UserLoginMetadata, or 0.
func (c *Client) storedUserRevision() int64 {
	if c.UserLogin == nil {
		return 0
	}
	c.metaMu.Lock()
	defer c.metaMu.Unlock()
	if meta, ok := c.UserLogin.Metadata.(*UserLoginMetadata); ok && meta != nil {
		return meta.UserRevision
	}
	return 0
}

// catchUpUserFrom replays every event since fromRev through catch_up_user (see catchUpAfterReconnect).
func (c *Client) catchUpUserFrom(ctx context.Context, fromRev int64) error {
	maxUserRev := fromRev
	for page := 0; page < catchUpMaxPages; page++ {
		pageStartRev := maxUserRev
		reqBytes, err := pb.Marshal(&pb.CatchUpUserRequest{
			Range: &pb.CatchUpRange{
				FromRevisionTimestamp: pb.Int64(pageStartRev),
			},
		})
		if err != nil {
			return fmt.Errorf("marshal catch_up_user request: %w", err)
		}
		respBytes, err := c.rpcCall(ctx, "catch_up_user", reqBytes)
		if err != nil {
			return fmt.Errorf("catch_up_user failed: %w", err)
		}

		var resp pb.CatchUpResponse
		if err := pb.Unmarshal(respBytes, &resp); err != nil {
			return fmt.Errorf("decode catch_up_user response: %w", err)
		}

		if isCatchUpAborted(resp.GetStatus()) {
			return c.syncWorld(ctx)
		}

		if r := resp.GetReadRevision().GetTimestamp(); r > maxUserRev {
			maxUserRev = r
		}

		for _, evt := range resp.GetEvents() {
			if r := evt.GetUserRevision().GetTimestamp(); r > maxUserRev {
				maxUserRev = r
			}
			remoteEvts, err := c.translateEvent(ctx, evt, false, false)
			if err != nil {
				return err
			}
			for _, re := range remoteEvts {
				c.queueRemoteEvent(ctx, re)
			}
		}

		if resp.GetStatus() != pb.CatchUpResponse_PAGINATED || maxUserRev <= pageStartRev {
			break
		}
	}

	if maxUserRev > fromRev {
		return c.advanceUserRevision(ctx, maxUserRev)
	}
	return nil
}

// catchUpGroup calls POST /u/0/api/catch_up_group for a single portal with from_revision = PortalMetadata.GroupRevision,
// follows PAGINATED responses up to catchUpMaxPages, translates and dispatches every returned Event,
// falls back to syncWorld when from_revision == 0 or CatchUpResponse.status is ABORTED_*, and advances
// only that portal's group_revision after all pages are processed.
func (c *Client) catchUpGroup(ctx context.Context, portal *bridgev2.Portal) error {
	if portal == nil {
		return fmt.Errorf("catchUpGroup called with nil portal")
	}
	isDM, rawID, err := ParsePortalID(portal.ID)
	if err != nil {
		return err
	}
	var fromRev int64
	c.metaMu.Lock()
	if meta, ok := portal.Metadata.(*PortalMetadata); ok && meta != nil {
		fromRev = meta.GroupRevision
	}
	c.metaMu.Unlock()
	if fromRev <= 0 {
		return c.syncWorld(ctx)
	}

	groupID := pb.PartsToGroupID(rawID, isDM)
	maxGroupRev := fromRev
	for page := 0; page < catchUpMaxPages; page++ {
		pageStartRev := maxGroupRev
		reqBytes, err := pb.Marshal(&pb.CatchUpGroupRequest{
			GroupId: groupID,
			Range: &pb.CatchUpRange{
				FromRevisionTimestamp: pb.Int64(pageStartRev),
			},
		})
		if err != nil {
			return fmt.Errorf("marshal catch_up_group request: %w", err)
		}

		respBytes, err := c.rpcCall(ctx, "catch_up_group", reqBytes)
		if err != nil {
			return fmt.Errorf("catch_up_group failed: %w", err)
		}

		var resp pb.CatchUpResponse
		if err := pb.Unmarshal(respBytes, &resp); err != nil {
			return fmt.Errorf("decode catch_up_group response: %w", err)
		}

		if isCatchUpAborted(resp.GetStatus()) {
			return c.syncWorld(ctx)
		}

		if r := resp.GetReadRevision().GetTimestamp(); r > maxGroupRev {
			maxGroupRev = r
		}

		for _, evt := range resp.GetEvents() {
			if r := evt.GetGroupRevision().GetTimestamp(); r > maxGroupRev {
				maxGroupRev = r
			}
			if evt.GetGroupId() == nil {
				evt.GroupId = groupID
			}
			remoteEvts, err := c.translateEvent(ctx, evt, false, false)
			if err != nil {
				return err
			}
			for _, re := range remoteEvts {
				c.queueRemoteEvent(ctx, re)
			}
		}

		if resp.GetStatus() != pb.CatchUpResponse_PAGINATED || maxGroupRev <= pageStartRev {
			break
		}
	}

	if maxGroupRev > fromRev {
		c.metaMu.Lock()
		meta, ok := portal.Metadata.(*PortalMetadata)
		if !ok || meta == nil {
			meta = &PortalMetadata{}
			portal.Metadata = meta
		}
		if maxGroupRev > meta.GroupRevision {
			meta.GroupRevision = maxGroupRev
			meta.Revision = maxGroupRev
		}
		saveErr := portal.Save(ctx)
		c.metaMu.Unlock()
		return saveErr
	}
	return nil
}

// normalizeEmojiForDisplay ensures bare heart "\u2764" (without U+FE0F) is normalized
// to "❤️" ("\u2764\uFE0F") for Vitruvian Courier display while keeping EmojiID stripped of U+FE0F.
func normalizeEmojiForDisplay(raw string) (bareEmoji string, displayEmoji string) {
	bare := strings.ReplaceAll(raw, "\uFE0F", "")
	if bare == "\u2764" {
		return bare, "\u2764\uFE0F"
	}
	return bare, raw
}

// translateWebChannelEvent splits a Google Chat Event (singular body + repeated bodies)
// and translates each EventBody into the corresponding bridgev2.RemoteEvent.
func (c *Client) translateWebChannelEvent(ctx context.Context, eventProto []byte) ([]bridgev2.RemoteEvent, error) {
	return c.translateEventProto(ctx, eventProto, true, true)
}

func (c *Client) translateEventProto(
	ctx context.Context,
	eventProto []byte,
	advanceUserRev bool,
	advanceGroupRev bool,
) ([]bridgev2.RemoteEvent, error) {
	var evt pb.Event
	if err := pb.Unmarshal(eventProto, &evt); err != nil {
		return nil, fmt.Errorf("decode event protobuf: %w", err)
	}
	return c.translateEvent(ctx, &evt, advanceUserRev, advanceGroupRev)
}

func (c *Client) translateEvent(
	ctx context.Context,
	evt *pb.Event,
	advanceUserRev bool,
	advanceGroupRev bool,
) ([]bridgev2.RemoteEvent, error) {
	if evt == nil {
		return nil, nil
	}
	outerRawGroupID, outerIsDM, hasOuterGroupID := pb.GroupIDToParts(evt.GetGroupId())
	outerEventType := evt.GetType()
	userRev := evt.GetUserRevision().GetTimestamp()
	groupRev := evt.GetGroupRevision().GetTimestamp()

	var bodies []*pb.Event_EventBody
	if evt.GetBody() != nil {
		bodies = append(bodies, evt.GetBody())
	}
	bodies = append(bodies, evt.GetBodies()...)

	var out []bridgev2.RemoteEvent
	for _, body := range bodies {
		evts, err := c.translateSingleEventBody(ctx, outerIsDM, outerRawGroupID, hasOuterGroupID, outerEventType, body)
		if err != nil {
			return nil, err
		}
		out = append(out, evts...)
	}

	if advanceUserRev && userRev > 0 {
		_ = c.advanceUserRevision(ctx, userRev)
	}
	if advanceGroupRev && groupRev > 0 && hasOuterGroupID {
		var pid networkid.PortalID
		if outerIsDM {
			pid = MakeDMPortalID(outerRawGroupID)
		} else {
			pid = MakeSpacePortalID(outerRawGroupID)
		}
		_ = c.advancePortalGroupRevision(ctx, networkid.PortalKey{ID: pid, Receiver: c.UserLogin.ID}, groupRev)
	}

	return out, nil
}

func (c *Client) portalKeyFromGroup(isDM bool, rawGroupID string) networkid.PortalKey {
	var pid networkid.PortalID
	if isDM {
		pid = MakeDMPortalID(rawGroupID)
	} else {
		pid = MakeSpacePortalID(rawGroupID)
	}
	var receiver networkid.UserLoginID
	if c.UserLogin != nil {
		receiver = c.UserLogin.ID
	}
	return networkid.PortalKey{ID: pid, Receiver: receiver}
}

func (c *Client) translateSingleEventBody(
	ctx context.Context,
	outerIsDM bool,
	outerRawGroupID string,
	hasOuterGroupID bool,
	outerEventType pb.Event_EventType,
	body *pb.Event_EventBody,
) ([]bridgev2.RemoteEvent, error) {
	if body == nil {
		return nil, nil
	}
	bodyEventType := outerEventType
	if body.EventType != nil && body.GetEventType() != pb.Event_UNKNOWN {
		bodyEventType = body.GetEventType()
	}

	var out []bridgev2.RemoteEvent

	// 1 & 2: MESSAGE_POSTED or MESSAGE_UPDATED
	if msgPosted := body.GetMessagePosted(); msgPosted != nil && msgPosted.GetMessage() != nil {
		pm := parseMessageFromProto(msgPosted.GetMessage())
		isDM, rawGroupID, ok := outerIsDM, outerRawGroupID, hasOuterGroupID
		if !ok && pm.hasGroupID {
			isDM, rawGroupID, ok = pm.isDM, pm.groupRawID, true
		}
		if ok && pm.messageID != "" {
			portalKey := c.portalKeyFromGroup(isDM, rawGroupID)
			senderID := MakeUserID(pm.senderGaiaID)
			sender := bridgev2.EventSender{
				Sender:   senderID,
				IsFromMe: c.IsThisUser(ctx, senderID),
			}
			targetID := MakeMessageID(pm.topicID, pm.messageID)
			if bodyEventType == pb.Event_MESSAGE_UPDATED {
				editTS := pm.lastEditUsec
				if editTS == 0 {
					editTS = pm.lastUpdateUsec
				}
				if editTS == 0 {
					editTS = pm.createTimeUsec
				}
				pmCopy := pm
				out = append(out, &simplevent.Message[parsedMessage]{
					EventMeta: simplevent.EventMeta{
						Type:        bridgev2.RemoteEventEdit,
						PortalKey:   portalKey,
						Sender:      sender,
						Timestamp:   time.UnixMicro(editTS),
						StreamOrder: editTS,
					},
					ID:            targetID,
					TargetMessage: targetID,
					Data:          pmCopy,
					ConvertEditFunc: func(editCtx context.Context, _ *bridgev2.Portal, _ bridgev2.MatrixAPI, existing []*database.Message, data parsedMessage) (*bridgev2.ConvertedEdit, error) {
						if len(existing) > 0 && existing[0] != nil {
							meta, ok := existing[0].Metadata.(*MessageMetadata)
							if !ok || meta == nil {
								meta = &MessageMetadata{}
								existing[0].Metadata = meta
							}
							if meta.LastEditTime > 0 && editTS <= meta.LastEditTime {
								return nil, bridgev2.ErrIgnoringRemoteEvent
							}
							meta.LastEditTime = editTS
						}
						cm, err := c.convertParsedMessage(editCtx, data)
						if err != nil {
							return nil, err
						}
						var editedParts []*bridgev2.ConvertedEditPart
						if len(existing) > 0 && len(cm.Parts) > 0 {
							if partMeta, ok := cm.Parts[0].DBMetadata.(*MessageMetadata); ok && partMeta != nil {
								partMeta.LastEditTime = editTS
							}
							editedParts = append(editedParts, cm.Parts[0].ToEditPart(existing[0]))
						}
						return &bridgev2.ConvertedEdit{ModifiedParts: editedParts}, nil
					},
				})
			} else {
				pmCopy := pm
				var convOnce sync.Once
				var convMsg *bridgev2.ConvertedMessage
				var convErr error
				out = append(out, &simplevent.Message[parsedMessage]{
					EventMeta: simplevent.EventMeta{
						Type:         bridgev2.RemoteEventMessage,
						PortalKey:    portalKey,
						CreatePortal: true,
						Sender:       sender,
						Timestamp:    time.UnixMicro(pm.createTimeUsec),
						StreamOrder:  pm.createTimeUsec,
					},
					ID:            targetID,
					TransactionID: networkid.TransactionID(pm.localID),
					Data:          pmCopy,
					ConvertMessageFunc: func(convCtx context.Context, _ *bridgev2.Portal, _ bridgev2.MatrixAPI, data parsedMessage) (*bridgev2.ConvertedMessage, error) {
						convOnce.Do(func() {
							convMsg, convErr = c.convertParsedMessage(convCtx, data)
						})
						return convMsg, convErr
					},
				})
			}
		}
	}

	// 3: MESSAGE_DELETED
	if msgDeleted := body.GetMessageDeleted(); msgDeleted != nil {
		isDM, rawGroupID, hasGroup := outerIsDM, outerRawGroupID, hasOuterGroupID
		dm, rg, hg, topicID, msgID := extractMessageIDParts(msgDeleted.GetMessageId())
		if !hasGroup && hg {
			isDM, rawGroupID, hasGroup = dm, rg, true
		}
		if hasGroup && msgID != "" {
			out = append(out, &simplevent.MessageRemove{
				EventMeta: simplevent.EventMeta{
					Type:      bridgev2.RemoteEventMessageRemove,
					PortalKey: c.portalKeyFromGroup(isDM, rawGroupID),
					Timestamp: time.UnixMicro(msgDeleted.GetTimestamp()),
				},
				TargetMessage: MakeMessageID(topicID, msgID),
			})
		}
	}

	// 4: MESSAGE_REACTED
	if msgReaction := body.GetMessageReaction(); msgReaction != nil {
		isDM, rawGroupID, hasGroup := outerIsDM, outerRawGroupID, hasOuterGroupID
		dm, rg, hg, topicID, msgID := extractMessageIDParts(msgReaction.GetMessageId())
		if !hasGroup && hg {
			isDM, rawGroupID, hasGroup = dm, rg, true
		}
		actionType := msgReaction.GetType()
		if hasGroup && msgID != "" && (actionType == pb.MessageReactionEvent_ADD || actionType == pb.MessageReactionEvent_REMOVE) {
			evtType := bridgev2.RemoteEventReaction
			if actionType == pb.MessageReactionEvent_REMOVE {
				evtType = bridgev2.RemoteEventReactionRemove
			}
			bareEmoji, displayEmoji := normalizeEmojiForDisplay(msgReaction.GetEmoji().GetUnicode())
			senderID := MakeUserID(msgReaction.GetUserId().GetId())
			out = append(out, &simplevent.Reaction{
				EventMeta: simplevent.EventMeta{
					Type:      evtType,
					PortalKey: c.portalKeyFromGroup(isDM, rawGroupID),
					Sender: bridgev2.EventSender{
						Sender:   senderID,
						IsFromMe: c.IsThisUser(ctx, senderID),
					},
					Timestamp: time.UnixMicro(msgReaction.GetTimestamp()),
				},
				TargetMessage: MakeMessageID(topicID, msgID),
				EmojiID:       networkid.EmojiID(bareEmoji),
				Emoji:         displayEmoji,
			})
		}
	}

	// 5a: GROUP_READ_STATE_UPDATED
	if grs := body.GetGroupReadStateUpdatedEvent(); grs != nil {
		isDM, rawGroupID, hasGroup := outerIsDM, outerRawGroupID, hasOuterGroupID
		if rg, dm, ok := pb.GroupIDToParts(grs.GetGroupId()); ok {
			isDM, rawGroupID, hasGroup = dm, rg, true
		}
		mostRecentReadTime := grs.GetMostRecentReadTime()
		if hasGroup && mostRecentReadTime > 0 {
			ownID := c.ownUserID()
			readTime := time.UnixMicro(mostRecentReadTime)
			out = append(out, &simplevent.Receipt{
				EventMeta: simplevent.EventMeta{
					Type:      bridgev2.RemoteEventReadReceipt,
					PortalKey: c.portalKeyFromGroup(isDM, rawGroupID),
					Sender: bridgev2.EventSender{
						Sender:   ownID,
						IsFromMe: true,
					},
					Timestamp: readTime,
				},
				ReadUpTo: readTime,
			})
		}
	}

	// 5b: READ_RECEIPT_CHANGED
	if rrc := body.GetReadReceiptChanged(); rrc != nil {
		isDM, rawGroupID, hasGroup := outerIsDM, outerRawGroupID, hasOuterGroupID
		if rg, dm, ok := pb.GroupIDToParts(rrc.GetGroupId()); ok {
			isDM, rawGroupID, hasGroup = dm, rg, true
		}
		if hasGroup {
			out = append(out, c.readReceiptEvents(ctx, isDM, rawGroupID, rrc.GetReadReceiptSet())...)
		}
	}

	// 6: TYPING_STATE_CHANGED
	if tsc := body.GetTypingStateChanged(); tsc != nil {
		isDM, rawGroupID, hasGroup := outerIsDM, outerRawGroupID, hasOuterGroupID
		if rg, dm, ok := pb.GroupIDToParts(tsc.GetContext().GetGroupId()); ok {
			isDM, rawGroupID, hasGroup = dm, rg, true
		} else if rg, dm, ok := pb.GroupIDToParts(tsc.GetContext().GetTopicId().GetGroupId()); ok {
			isDM, rawGroupID, hasGroup = dm, rg, true
		}
		typerGaiaID := tsc.GetUserId().GetId()
		// An app does not type (members.go).
		if hasGroup && typerGaiaID != "" && c.isAppInGroup(ctx, isDM, rawGroupID, tsc.GetUserId()) {
			hasGroup = false
		}
		if hasGroup && typerGaiaID != "" {
			var timeout time.Duration
			if tsc.GetState() == pb.TypingState_TYPING {
				timeout = typingNotificationTimeout
			}
			senderID := MakeUserID(typerGaiaID)
			out = append(out, &simplevent.Typing{
				EventMeta: simplevent.EventMeta{
					Type:      bridgev2.RemoteEventTyping,
					PortalKey: c.portalKeyFromGroup(isDM, rawGroupID),
					Sender: bridgev2.EventSender{
						Sender:   senderID,
						IsFromMe: c.IsThisUser(ctx, senderID),
					},
					Timestamp: time.UnixMicro(tsc.GetStartTimestampUsec()),
				},
				Timeout: timeout,
			})
		}
	}

	// 7: MEMBERSHIP_CHANGED
	if mc := body.GetMembershipChanged(); mc != nil && mc.GetNewMembership() != nil {
		isDM, rawGroupID, hasGroup := outerIsDM, outerRawGroupID, hasOuterGroupID
		nm := mc.GetNewMembership()
		memberGaiaID := nm.GetId().GetMemberId().GetUserId().GetId()
		if rg, dm, ok := pb.GroupIDToParts(nm.GetId().GetGroupId()); ok {
			isDM, rawGroupID, hasGroup = dm, rg, true
		}
		// An app joining or leaving is not a member joining or leaving (members.go).
		if hasGroup && memberGaiaID != "" &&
			c.isAppInGroup(ctx, isDM, rawGroupID, nm.GetId().GetMemberId().GetUserId()) {
			hasGroup = false
		}
		if hasGroup && memberGaiaID != "" {
			evMembership := event.MembershipJoin
			switch nm.GetMembershipState() {
			case pb.MembershipState_MEMBER_INVITED:
				evMembership = event.MembershipInvite
			case pb.MembershipState_MEMBER_NOT_A_MEMBER:
				evMembership = event.MembershipLeave
			}
			uid := MakeUserID(memberGaiaID)
			memberMap := bridgev2.ChatMemberMap{
				uid: {
					EventSender: bridgev2.EventSender{
						Sender:   uid,
						IsFromMe: c.IsThisUser(ctx, uid),
					},
					Membership: evMembership,
				},
			}
			out = append(out, &simplevent.ChatInfoChange{
				EventMeta: simplevent.EventMeta{
					Type:         bridgev2.RemoteEventChatInfoChange,
					PortalKey:    c.portalKeyFromGroup(isDM, rawGroupID),
					CreatePortal: true,
				},
				ChatInfoChange: &bridgev2.ChatInfoChange{
					MemberChanges: &bridgev2.ChatMemberList{
						MemberMap: memberMap,
					},
				},
			})
		}
	}

	return out, nil
}

// Test request inspection helpers using generated protobuf types.

func decodeListTopicsPageSizeForTopics(req []byte) int64 {
	var r pb.ListTopicsRequest
	if err := pb.Unmarshal(req, &r); err != nil {
		return 0
	}
	return int64(r.GetPageSizeForTopics())
}

func decodeCatchUpUserFromRevision(req []byte) int64 {
	var r pb.CatchUpUserRequest
	if err := pb.Unmarshal(req, &r); err != nil {
		return 0
	}
	return r.GetRange().GetFromRevisionTimestamp()
}

func decodeCatchUpGroupFromRevision(req []byte) int64 {
	var r pb.CatchUpGroupRequest
	if err := pb.Unmarshal(req, &r); err != nil {
		return 0
	}
	return r.GetRange().GetFromRevisionTimestamp()
}
