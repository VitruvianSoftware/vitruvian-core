// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

// Package store is courier.db: the single source of truth that stands in for a Matrix server.
package store

import (
	"context"
	"database/sql"
	_ "embed"
	"encoding/json"
	"errors"
	"strings"
	"sync"
	"time"

	"go.mau.fi/util/dbutil"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/ids"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/media"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/sqlite"
)

//go:embed schema.sql
var schema string

type Room struct {
	ID, Network, Name, Topic, AvatarURI   string
	RemoteName, LocalName, LocalAvatarURI string
	SpamReportedAt                        int64
	MergeID                               string
	Hidden                                bool
	IsDirect                              bool
	CreatedAt                             time.Time
	// LoginID is the account (bridgev2 user login) the chat belongs to, from its bridge info's fi.mau.receiver
	// (SetRoomLogin). "" is a chat every login of its network shares (a WhatsApp group), or one whose login isn't
	// known yet (every chat a store before milestone 4.4 kept).
	LoginID string
}

type Profile struct {
	UserID      string
	DisplayName string
	AvatarURI   string
	UpdatedTS   int64
	Identifiers []string
	Timezone    string
	IsBot       bool
}

type LinkPreview struct {
	MatchedURL  string `json:"matched_url,omitempty"`
	URL         string `json:"url,omitempty"`
	Title       string `json:"title,omitempty"`
	SiteName    string `json:"site_name,omitempty"`
	Description string `json:"description,omitempty"`
	ImagePath   string `json:"image_path,omitempty"`
	ImageWidth  int    `json:"image_width,omitempty"`
	ImageHeight int    `json:"image_height,omitempty"`
	BlurHash    string `json:"blurhash,omitempty"`
}

type Event struct {
	RoomID, EventID, Sender, Type string
	StateKey                      *string
	Content                       json.RawMessage
	TS                            time.Time
	Status, StatusReason          string
	Seq                           int64     // arrival order in this store; breaks ties between equal timestamps
	DeletedForMe                  bool      // Delete for Me: gone on this Mac, with no placeholder (also redacted)
	ExpiresAt                     time.Time // when an after_send disappearing timer takes it; zero = never

	Kind          string
	MediaPath     string
	ThumbnailPath string
	BlurHash      string
	DurationMS    int
	Waveform      []int
	IsGIF         bool
	IsAnimated    bool
	ViewOnce      bool
	GeoURI        string
	LinkPreviews  []LinkPreview
	Played        bool
}

// Change is one entry of the change feed. Seq is set on "event" and "status" changes: it is the event's seq, except
// for the one "event" change InsertEvents publishes per chat, where EventID is the batch's oldest event and Seq the
// chat's latest arrival (EventsBySeq reads the batch).
type Change struct {
	Kind, RoomID, EventID string
	Seq                   int64
}

// ChangeResync is the Kind of the change a subscriber is given after changes for it were dropped: it has missed
// something, so it must re-read everything it shows. It carries no room or event.
const ChangeResync = "resync"

type Store struct {
	db     *dbutil.Database
	dbPath string
	seq    int64
	mu     sync.Mutex // guards seq and subs
	subs   map[chan Change]*subscriber

	cfgMu        sync.RWMutex      // guards clock and networkNames
	clock        func() time.Time  // SetClock; time.Now by default
	networkNames map[string]string // SetNetworkNames: network name → display name
	mediaStore   *media.Store      // SetMediaStore: optional blob store for view-once cleanup

	typingMu sync.Mutex
	typing   map[string]map[string]*typingEntry // room ID → user ID → who is typing there, until when
	// afterFunc is time.AfterFunc, returning the timer's Stop. Tests replace it to fire typing expiries by hand.
	afterFunc func(time.Duration, func()) (stop func() bool)

	// backfillNow and backfillBudget time a backfill batch: time.Now and BackfillTimeBudget. Tests replace them so
	// that a batch runs out of time without depending on how fast the machine is.
	backfillNow    func() time.Time
	backfillBudget time.Duration

	// mediaPutGrace: a storage clean-up leaves any blob written this long before it started (SetMediaPutGrace).
	mediaPutGrace time.Duration
	// storageCleanupBeforeDelete, when set, runs after a storage clean-up has decided what to delete and before it
	// deletes. Tests use it to write a blob mid-clean-up.
	storageCleanupBeforeDelete func()
}

// subscriber is one change feed. dropped is set when a change could not be delivered to it; guarded by Store.mu.
type subscriber struct{ dropped bool }

func Open(path string) (*Store, error) {
	db, err := sqlite.Open(path)
	if err != nil {
		return nil, err
	}
	if _, err = db.Exec(context.Background(), schema); err != nil {
		db.Close()
		return nil, err
	}
	if err = migrate(context.Background(), db); err != nil {
		db.Close()
		return nil, err
	}
	s := &Store{
		db: db, dbPath: path, subs: map[chan Change]*subscriber{}, clock: time.Now, typing: map[string]map[string]*typingEntry{},
		afterFunc:   func(d time.Duration, f func()) func() bool { return time.AfterFunc(d, f).Stop },
		backfillNow: time.Now, backfillBudget: BackfillTimeBudget, mediaPutGrace: DefaultMediaPutGrace,
	}
	if err = db.QueryRow(context.Background(), "SELECT COALESCE(MAX(seq),0) FROM events").Scan(&s.seq); err != nil {
		db.Close()
		return nil, err
	}
	return s, nil
}

func (s *Store) Close() error { return s.db.Close() }

// SetMediaStore attaches a local media blob store so MarkMediaPlayed can delete unreferenced view-once blobs.
func (s *Store) SetMediaStore(ms *media.Store) {
	s.cfgMu.Lock()
	s.mediaStore = ms
	s.cfgMu.Unlock()
}

func (s *Store) getMediaStore() *media.Store {
	s.cfgMu.RLock()
	defer s.cfgMu.RUnlock()
	return s.mediaStore
}

// publish hands c to every subscriber without ever waiting for one. A subscriber whose buffer is full loses c and
// is marked; the next change that reaches it is preceded by one ChangeResync, however many it lost, so it never
// goes stale without knowing. The resync and that change go in together: until the buffer has room for both, the
// subscriber keeps dropping. Only publish sends on the channels, under s.mu, so len(ch) cannot grow under it.
func (s *Store) publish(c Change) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for ch, sub := range s.subs {
		if sub.dropped {
			if cap(ch)-len(ch) < 2 {
				continue // still no room for the resync and the change after it
			}
			ch <- Change{Kind: ChangeResync}
			sub.dropped = false
		}
		select {
		case ch <- c:
		default:
			sub.dropped = true
		}
	}
}

// SubscriberBuffer is how many changes a subscriber's feed holds before changes for it are dropped.
const SubscriberBuffer = 256

// Feed is one subscriber's change feed. C delivers the changes. A feed that falls more than SubscriberBuffer
// changes behind loses changes; it learns that either in band (a ChangeResync before the next change it can take)
// or by asking TakeDropped once it has caught up, whichever comes first. Each drop is reported once, one way.
type Feed struct {
	C  <-chan Change
	s  *Store
	ch chan Change
}

// Feed subscribes to the change feed. Close it when done.
func (s *Store) Feed() *Feed {
	ch := make(chan Change, SubscriberBuffer)
	s.mu.Lock()
	s.subs[ch] = &subscriber{}
	s.mu.Unlock()
	return &Feed{C: ch, s: s, ch: ch}
}

// TakeDropped reports whether changes were dropped for this feed since it was last told, and clears that, but only
// when nothing is waiting in C: a reader asks once it has read everything, and then re-reads all it shows. It is
// false while changes are still queued, because the reader has not caught up yet.
func (f *Feed) TakeDropped() bool {
	f.s.mu.Lock()
	defer f.s.mu.Unlock()
	sub := f.s.subs[f.ch]
	if sub == nil || !sub.dropped || len(f.ch) > 0 {
		return false
	}
	sub.dropped = false
	return true
}

// Close ends the subscription.
func (f *Feed) Close() {
	f.s.mu.Lock()
	delete(f.s.subs, f.ch)
	f.s.mu.Unlock()
}

// Subscribe returns a buffered change feed and a cancel function. A subscriber that falls more than
// SubscriberBuffer changes behind loses changes, and is then given a ChangeResync before the next one it gets.
// A reader that must hear about a drop even if nothing changes after it uses Feed and TakeDropped.
func (s *Store) Subscribe() (<-chan Change, func()) {
	f := s.Feed()
	return f.C, f.Close
}

func b2i(b bool) int {
	if b {
		return 1
	}
	return 0
}

func (s *Store) UpsertRoom(ctx context.Context, r Room) error {
	if r.CreatedAt.IsZero() {
		r.CreatedAt = time.Now()
	}
	// The room and its search doc change together. The doc holds only the name and whether the chat is a DM (its
	// network never changes), so it is re-written only when one of those does: a network sends the same chat again
	// often, for a new topic or picture, and that leaves the doc alone (Ruling 37).
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		var oldName string
		var oldDirect bool
		err := s.db.QueryRow(ctx, "SELECT name, is_direct FROM rooms WHERE room_id=$1", r.ID).Scan(&oldName, &oldDirect)
		known := err == nil
		if err != nil && !errors.Is(err, sql.ErrNoRows) {
			return err
		}
		// The login is kept on an update: it comes from the chat's bridge info (SetRoomLogin), not from the chat.
		_, err = s.db.Exec(ctx, `INSERT INTO rooms (room_id, network, name, topic, avatar_uri, is_direct, created_at, login_id)
			VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
			ON CONFLICT(room_id) DO UPDATE SET name=excluded.name, topic=excluded.topic, avatar_uri=excluded.avatar_uri, is_direct=excluded.is_direct`,
			r.ID, r.Network, r.Name, r.Topic, r.AvatarURI, b2i(r.IsDirect), r.CreatedAt.UnixMilli(), r.LoginID)
		if err != nil || known && oldName == r.Name && oldDirect == r.IsDirect {
			return err
		}
		return s.indexChat(ctx, r)
	})
	if err == nil {
		s.publish(Change{Kind: "room", RoomID: r.ID})
	}
	return err
}

func scanRoom(row dbutil.Scannable) (Room, error) {
	var r Room
	var direct, hidden int
	var created int64
	err := row.Scan(
		&r.ID, &r.Network, &r.Name, &r.RemoteName, &r.LocalName, &r.Topic,
		&r.AvatarURI, &r.LocalAvatarURI, &r.SpamReportedAt, &r.MergeID, &hidden,
		&direct, &created, &r.LoginID,
	)
	r.Hidden, r.IsDirect, r.CreatedAt = hidden == 1, direct == 1, time.UnixMilli(created)
	return r, err
}

const roomSelectFrom = `SELECT r.room_id, r.network,
	r.name, r.name, COALESCE(p.local_name, ''), r.topic,
	r.avatar_uri, COALESCE(p.local_avatar_uri, ''),
	COALESCE(p.spam_reported_at, 0),
	COALESCE((SELECT mcr.merge_id FROM merged_chat_rooms mcr WHERE mcr.room_id = r.room_id LIMIT 1), ''),
	COALESCE(p.hidden, 0),
	r.is_direct, r.created_at, r.login_id
FROM rooms r
LEFT JOIN room_prefs p ON p.room_id = r.room_id`

// SetRoomLogin records the login (account) roomID belongs to; "" is a chat every login shares. It publishes
// nothing: it changes nothing a person sees by itself (the row's account tag is read with the chat). An unknown chat
// is ErrNotFound.
func (s *Store) SetRoomLogin(ctx context.Context, roomID, loginID string) error {
	res, err := s.db.Exec(ctx, "UPDATE rooms SET login_id=$2 WHERE room_id=$1", roomID, loginID)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n == 0 {
		return ErrNotFound
	}
	return nil
}

// FillRoomLogins gives each of network's chats that has no login yet its login from logins (room ID → login ID):
// the chats kept before milestone 4.4, or before a second account was added, whose bridge info (fi.mau.receiver,
// SetRoomLogin) bridgev2 resends only when a name or avatar changes. A chat with a login keeps it, and one not in
// logins (no portal, or a portal every login shares) stays "". One statement, so a network's start costs one write.
// Unlike SetRoomLogin it publishes a "room" change for each chat it fills: the inbox has read those rows already,
// without their account tag. It answers how many it filled.
func (s *Store) FillRoomLogins(ctx context.Context, network string, logins map[string]string) (int, error) {
	if len(logins) == 0 {
		return 0, nil
	}
	raw, err := json.Marshal(logins)
	if err != nil {
		return 0, err
	}
	rows, err := s.db.Query(ctx, `UPDATE rooms SET login_id=(SELECT value FROM json_each($2) WHERE key=rooms.room_id)
		WHERE network=$1 AND login_id='' AND room_id IN (SELECT key FROM json_each($2)) RETURNING room_id`,
		network, string(raw))
	if err != nil {
		return 0, err
	}
	var filled []string
	for rows.Next() {
		var roomID string
		if err := rows.Scan(&roomID); err != nil {
			rows.Close()
			return 0, err
		}
		filled = append(filled, roomID)
	}
	if err := rows.Close(); err != nil {
		return 0, err
	}
	if err := rows.Err(); err != nil {
		return 0, err
	}
	for _, roomID := range filled {
		s.publish(Change{Kind: "room", RoomID: roomID})
	}
	return len(filled), nil
}

func (s *Store) GetRoom(ctx context.Context, roomID string) (Room, bool, error) {
	r, err := scanRoom(s.db.QueryRow(ctx, roomSelectFrom+" WHERE r.room_id=$1", roomID))
	if errors.Is(err, sql.ErrNoRows) {
		return Room{}, false, nil
	}
	return r, err == nil, err
}

func (s *Store) ListRooms(ctx context.Context) ([]Room, error) {
	rows, err := s.db.Query(ctx, roomSelectFrom+" ORDER BY r.created_at DESC")
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Room
	for rows.Next() {
		r, err := scanRoom(rows)
		if err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, rows.Err()
}

// DeleteRoom forgets a chat and everything in it. Its messages, its name and its members go with it, and so does
// their search text: the triggers of migration 4 take out the docs of its messages and its name, and the doc of
// everyone who was in it is re-written without the names and the network only this chat knew.
func (s *Store) DeleteRoom(ctx context.Context, roomID string) error {
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		people, err := s.memberIDs(ctx, roomID)
		if err != nil {
			return err
		}
		if _, err = s.db.Exec(ctx, "DELETE FROM rooms WHERE room_id=$1", roomID); err != nil {
			return err
		}
		for _, userID := range people {
			if err = s.indexPerson(ctx, userID); err != nil {
				return err
			}
		}
		return nil
	})
	if err == nil {
		s.publish(Change{Kind: "room", RoomID: roomID})
	}
	return err
}

// memberIDs lists the user IDs of a chat's member rows.
func (s *Store) memberIDs(ctx context.Context, roomID string) ([]string, error) {
	rows, err := s.db.Query(ctx, "SELECT user_id FROM members WHERE room_id=$1", roomID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []string
	for rows.Next() {
		var u string
		if err := rows.Scan(&u); err != nil {
			return nil, err
		}
		out = append(out, u)
	}
	return out, rows.Err()
}

func (s *Store) SetMember(ctx context.Context, roomID, userID string, content json.RawMessage) error {
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		_, err := s.db.Exec(ctx, `INSERT INTO members (room_id, user_id, content) VALUES ($1,$2,$3)
			ON CONFLICT(room_id, user_id) DO UPDATE SET content=excluded.content`, roomID, userID, string(content))
		if err != nil {
			return err
		}
		return s.indexPerson(ctx, userID)
	})
	if err == nil {
		s.publish(Change{Kind: "member", RoomID: roomID})
	}
	return err
}

func (s *Store) Members(ctx context.Context, roomID string) (map[string]json.RawMessage, error) {
	rows, err := s.db.Query(ctx, "SELECT user_id, content FROM members WHERE room_id=$1", roomID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := map[string]json.RawMessage{}
	for rows.Next() {
		var u, c string
		if err := rows.Scan(&u, &c); err != nil {
			return nil, err
		}
		out[u] = json.RawMessage(c)
	}
	return out, rows.Err()
}

func (s *Store) DeleteMember(ctx context.Context, roomID, userID string) error {
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		if _, err := s.db.Exec(ctx, "DELETE FROM members WHERE room_id=$1 AND user_id=$2", roomID, userID); err != nil {
			return err
		}
		return s.indexPerson(ctx, userID)
	})
	if err == nil {
		s.publish(Change{Kind: "member", RoomID: roomID})
	}
	return err
}

// SetProfile records a user's global display name and avatar. A nil argument leaves that field unchanged;
// a pointer to an empty string clears it.
func (s *Store) SetProfile(ctx context.Context, userID string, displayName, avatarURI *string) error {
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		_, err := s.db.Exec(ctx, `INSERT INTO profiles (user_id, display_name, avatar_uri) VALUES ($1, COALESCE($2,''), COALESCE($3,''))
			ON CONFLICT(user_id) DO UPDATE SET display_name=COALESCE($2, display_name), avatar_uri=COALESCE($3, avatar_uri)`,
			userID, displayName, avatarURI)
		if err != nil {
			return err
		}
		return s.indexPerson(ctx, userID)
	})
	if err == nil {
		s.publish(Change{Kind: "profile"})
	}
	return err
}

// UpsertProfile records a user's global profile without clobbering existing extra metadata (Identifiers, Timezone,
// IsBot) or AvatarURI when the incoming fields are empty. A plain UpsertProfile leaves is_bot alone; SetProfileExtraMeta
// is the authoritative writer of is_bot from the bridge.
func (s *Store) UpsertProfile(ctx context.Context, p Profile) error {
	idsJSON := "[]"
	hasIDs := len(p.Identifiers) > 0
	if hasIDs {
		b, err := json.Marshal(p.Identifiers)
		if err != nil {
			return err
		}
		idsJSON = string(b)
	}
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		_, err := s.db.Exec(ctx, `INSERT INTO profiles (user_id, display_name, avatar_uri, identifiers_json, tz)
			VALUES ($1, $2, $3, $4, $5)
			ON CONFLICT(user_id) DO UPDATE SET
			  display_name = CASE WHEN excluded.display_name <> '' THEN excluded.display_name ELSE profiles.display_name END,
			  avatar_uri = CASE WHEN excluded.avatar_uri <> '' THEN excluded.avatar_uri ELSE profiles.avatar_uri END,
			  identifiers_json = CASE WHEN $6 = 1 THEN excluded.identifiers_json ELSE profiles.identifiers_json END,
			  tz = CASE WHEN excluded.tz <> '' THEN excluded.tz ELSE profiles.tz END`,
			p.UserID, p.DisplayName, p.AvatarURI, idsJSON, p.Timezone, b2i(hasIDs))
		if err != nil {
			return err
		}
		return s.indexPerson(ctx, p.UserID)
	})
	if err == nil {
		s.publish(Change{Kind: "profile"})
	}
	return err
}

// SetProfileExtraMeta records a user's identifiers, timezone, and bot flag from bridgev2 extra profile metadata.
func (s *Store) SetProfileExtraMeta(ctx context.Context, userID string, identifiers []string, tz string, isBot bool) error {
	ids := identifiers
	if ids == nil {
		ids = []string{}
	}
	raw, err := json.Marshal(ids)
	if err != nil {
		return err
	}
	hasIDs := len(identifiers) > 0
	_, err = s.db.Exec(ctx, `INSERT INTO profiles (user_id, identifiers_json, tz, is_bot)
		VALUES ($1, $2, $3, $4)
		ON CONFLICT(user_id) DO UPDATE SET
		  identifiers_json = CASE WHEN $5 = 1 THEN excluded.identifiers_json ELSE profiles.identifiers_json END,
		  tz = CASE WHEN excluded.tz <> '' THEN excluded.tz ELSE profiles.tz END,
		  is_bot = excluded.is_bot`,
		userID, string(raw), tz, b2i(isBot), b2i(hasIDs))
	if err == nil {
		s.publish(Change{Kind: "profile"})
	}
	return err
}

func (s *Store) GetProfile(ctx context.Context, userID string) (Profile, bool, error) {
	var p Profile
	var idsJSON string
	var isBot int
	err := s.db.QueryRow(
		ctx,
		"SELECT user_id, display_name, avatar_uri, identifiers_json, tz, is_bot FROM profiles WHERE user_id=$1",
		userID,
	).Scan(&p.UserID, &p.DisplayName, &p.AvatarURI, &idsJSON, &p.Timezone, &isBot)
	if errors.Is(err, sql.ErrNoRows) {
		return Profile{}, false, nil
	}
	if err != nil {
		return Profile{}, false, err
	}
	p.IsBot = isBot != 0
	if idsJSON != "" && idsJSON != "[]" {
		if err := json.Unmarshal([]byte(idsJSON), &p.Identifiers); err != nil {
			return Profile{}, false, err
		}
	}
	return p, true, nil
}

// KnownE164 finds the international form of a national phone number among the phone identifiers ("tel:+…") of
// network's people: the one number made of a country code of one to three digits followed by exactly national. ok is
// false when none is, or when the codes found differ. It is how an account's own number, which a bridge may write
// without its country code, gets one: its own thread's ghost has the full number.
func (s *Store) KnownE164(ctx context.Context, network, national string) (string, bool, error) {
	if national == "" || strings.Trim(national, "0123456789") != "" {
		return "", false, nil
	}
	prefix := strings.NewReplacer(`\`, `\\`, `%`, `\%`, `_`, `\_`).Replace(network)
	rows, err := s.db.Query(ctx, `SELECT identifiers_json FROM profiles
		WHERE user_id LIKE $1 ESCAPE '\' AND identifiers_json LIKE $2`, "@"+prefix+`\_%`, "%"+national+"%")
	if err != nil {
		return "", false, err
	}
	defer rows.Close()
	found := ""
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return "", false, err
		}
		var identifiers []string
		if json.Unmarshal([]byte(raw), &identifiers) != nil {
			continue
		}
		for _, id := range identifiers {
			digits, ok := strings.CutPrefix(id, "tel:+")
			if !ok || strings.Trim(digits, "0123456789") != "" {
				continue
			}
			code, ok := strings.CutSuffix(digits, national)
			if !ok || len(code) < 1 || len(code) > 3 {
				continue
			}
			if found != "" && found != "+"+digits {
				return "", false, rows.Err() // two different country codes: not known
			}
			found = "+" + digits
		}
	}
	return found, found != "", rows.Err()
}

// SetRoomLocalOverride sets or clears the user's local ("Just for Me") name and avatar URI for roomID.
func (s *Store) SetRoomLocalOverride(ctx context.Context, roomID, localName, localAvatarURI string) error {
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		if _, err := s.db.Exec(ctx, `INSERT INTO room_prefs (room_id, local_name, local_avatar_uri) VALUES ($1, $2, $3)
			ON CONFLICT(room_id) DO UPDATE SET local_name=excluded.local_name, local_avatar_uri=excluded.local_avatar_uri`,
			roomID, localName, localAvatarURI); err != nil {
			return err
		}
		return s.indexChat(ctx, Room{ID: roomID})
	})
	if err == nil {
		s.publish(Change{Kind: "room", RoomID: roomID})
	}
	return err
}

// MarkRoomSpamReported records the Unix-millisecond timestamp when roomID was reported as spam.
func (s *Store) MarkRoomSpamReported(ctx context.Context, roomID string, reportedAtTS int64) error {
	_, err := s.db.Exec(ctx, `INSERT INTO room_prefs (room_id, spam_reported_at) VALUES ($1, $2)
		ON CONFLICT(room_id) DO UPDATE SET spam_reported_at=excluded.spam_reported_at`,
		roomID, reportedAtTS)
	if err == nil {
		s.publish(Change{Kind: "room", RoomID: roomID})
	}
	return err
}

// SetState stores a room's state event and reports whether that changed anything: storing the content already
// held under the same type and key writes nothing and is false.
func (s *Store) SetState(ctx context.Context, roomID, evType, stateKey string, content json.RawMessage) (bool, error) {
	res, err := s.db.Exec(ctx, `INSERT INTO state (room_id, type, state_key, content) VALUES ($1,$2,$3,$4)
		ON CONFLICT(room_id, type, state_key) DO UPDATE SET content=excluded.content WHERE content IS NOT excluded.content`,
		roomID, evType, stateKey, string(content))
	if err != nil {
		return false, err
	}
	n, err := res.RowsAffected()
	return n > 0, err
}

// RoomChanged tells subscribers a chat changed in a way the store keeps no column for (what the chat can do, from
// its stored state): it publishes a "room" change, and the app reads the chat again.
func (s *Store) RoomChanged(roomID string) {
	s.publish(Change{Kind: "room", RoomID: roomID})
}

func (s *Store) GetState(ctx context.Context, roomID, evType, stateKey string) (json.RawMessage, bool, error) {
	var c string
	err := s.db.QueryRow(ctx, "SELECT content FROM state WHERE room_id=$1 AND type=$2 AND state_key=$3", roomID, evType, stateKey).Scan(&c)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, false, nil
	}
	return json.RawMessage(c), err == nil, err
}

func (s *Store) InsertEvent(ctx context.Context, e Event) (bool, error) {
	seq := s.nextSeq()
	var inserted, cameBack bool
	// The event, the room's last_ts / last_event_id, its coming back from the archive and the search index change
	// together or not at all.
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		var err error
		inserted, cameBack, err = s.insertEvent(ctx, e, seq)
		return err
	})
	if err != nil {
		return false, err
	}
	s.publishInserted(e, seq, inserted, cameBack)
	return inserted, nil
}

// InsertEvents is InsertEvent for a batch of events (a backfill's history), written in ONE transaction: either all of
// them are stored or none are, and a failure half way leaves no half-filled page of history behind. It returns how
// many were new (an event already stored is skipped, so running the same batch again changes nothing). An event is
// placed in the timeline by its own time (ts, seq), so events older than the chat's first land before it; the chat's
// preview and last-message time move only for one newer than what the chat had, and the search index takes in every
// event written. Nothing is published until the transaction has committed, and then one "event" change per room
// that gained new events (carrying the oldest inserted event's ID and the room's latest seq) and at most one "room"
// change per room that came back from archive go out, so a large backfill burst never overflows SubscriberBuffer and
// forces a resync.
func (s *Store) InsertEvents(ctx context.Context, events []Event) (int, error) {
	if len(events) == 0 {
		return 0, nil
	}
	type landed struct {
		e                  Event
		seq                int64
		inserted, cameBack bool
	}
	out := make([]landed, 0, len(events))
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		out = out[:0] // a retried transaction starts again
		for _, e := range events {
			seq := s.nextSeq()
			inserted, cameBack, err := s.insertEvent(ctx, e, seq)
			if err != nil {
				return err
			}
			out = append(out, landed{e, seq, inserted, cameBack})
		}
		return nil
	})
	if err != nil {
		return 0, err
	}
	type roomPub struct {
		roomID   string
		hasEvent bool
		oldestTS int64
		oldestID string
		oldestSq int64
		maxSeq   int64
		cameBack bool
	}
	var roomOrder []string
	byRoom := make(map[string]*roomPub)
	n := 0
	for _, l := range out {
		if !l.inserted && !l.cameBack {
			continue
		}
		rp := byRoom[l.e.RoomID]
		if rp == nil {
			rp = &roomPub{roomID: l.e.RoomID}
			byRoom[l.e.RoomID] = rp
			roomOrder = append(roomOrder, l.e.RoomID)
		}
		if l.inserted {
			n++
			ts := l.e.TS.UnixMilli()
			if !rp.hasEvent || ts < rp.oldestTS || (ts == rp.oldestTS && l.seq < rp.oldestSq) {
				rp.hasEvent = true
				rp.oldestTS = ts
				rp.oldestID = l.e.EventID
				rp.oldestSq = l.seq
			}
			if l.seq > rp.maxSeq {
				rp.maxSeq = l.seq
			}
		}
		if l.cameBack {
			rp.cameBack = true
		}
	}
	for _, roomID := range roomOrder {
		rp := byRoom[roomID]
		if rp.hasEvent {
			s.publish(Change{Kind: "event", RoomID: rp.roomID, EventID: rp.oldestID, Seq: rp.maxSeq})
		}
		if rp.cameBack {
			s.publish(Change{Kind: "room", RoomID: rp.roomID})
		}
	}
	return n, nil
}

// RoomHasNoMessages reports whether roomID has no message yet (a message, sticker or poll: not a reaction, an edit
// or a state change): a backfill's first batch goes into such a chat as its start, not as older history.
func (s *Store) RoomHasNoMessages(ctx context.Context, roomID string) (bool, error) {
	var any bool
	err := s.db.QueryRow(ctx, `SELECT EXISTS (SELECT 1 FROM events WHERE room_id=$1 AND type IN (`+unreadTypes+`))`, roomID).Scan(&any)
	return !any, err
}

// nextSeq hands out the next arrival order.
func (s *Store) nextSeq() int64 {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.seq++
	return s.seq
}

// publishInserted publishes what InsertEvent publishes once insertEvent's transaction has committed.
func (s *Store) publishInserted(e Event, seq int64, inserted, cameBack bool) {
	if inserted {
		s.publish(Change{Kind: "event", RoomID: e.RoomID, EventID: e.EventID, Seq: seq})
	}
	if cameBack {
		s.publish(Change{Kind: "room", RoomID: e.RoomID})
	}
}

// insertEvent is InsertEvent's work inside the caller's transaction, so that the outbox can insert a message and
// change its own rows in one transaction: the event, the room's last_ts / last_event_id, its coming back from the
// archive and the search index. It publishes nothing; the caller runs publishInserted after the commit.
func (s *Store) insertEvent(ctx context.Context, e Event, seq int64) (inserted, cameBack bool, err error) {
	// A bridge's note of a timer change I just made here, which my own note already tells (Ruling 40): one note.
	if echo, err := s.echoesLocalNote(ctx, e); err != nil || echo {
		return false, false, err
	}
	e.TS = s.clampTS(e.TS) // a bridge's time can be any number: what the app subtracts must not overflow
	res, err := s.db.Exec(ctx, `INSERT INTO events (event_id, room_id, sender, type, state_key, content, ts, status, status_reason, seq, expires_at)
		VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT(event_id) DO NOTHING`,
		e.EventID, e.RoomID, e.Sender, e.Type, e.StateKey, string(e.Content), e.TS.UnixMilli(), e.Status, e.StatusReason, seq,
		afterSendExpiry(e.Content, e.TS))
	if err != nil {
		return false, false, err
	}
	n, _ := res.RowsAffected()
	inserted = n == 1
	// A redaction of e that came first deletes it now, before anything else looks at it, so a deleted message
	// never moves the chat, brings it back from the archive or cancels a pending auto-archive (Ruling 36). A
	// deleted redaction still deletes its own target, as one deleted after it arrived would have.
	var deleted bool
	if inserted {
		if deleted, err = s.redactedEarlier(ctx, e); err != nil {
			return false, false, err
		}
	}
	switch {
	case !inserted, deleted && isMessageLike(e.Type, e.Content):
	case isMessageLike(e.Type, e.Content):
		var prevLastTS int64
		if err = s.db.QueryRow(ctx, "SELECT COALESCE((SELECT last_ts FROM rooms WHERE room_id=$1), 0)", e.RoomID).Scan(&prevLastTS); err != nil {
			return false, false, err
		}
		// Only a message newer than the current newest moves the room: a backfilled older one must not.
		_, err = s.db.Exec(ctx, "UPDATE rooms SET last_ts=$2, last_event_id=$3 WHERE room_id=$1 AND $2 >= last_ts",
			e.RoomID, e.TS.UnixMilli(), e.EventID)
		if err == nil && e.Sender != "" && !isCallRecord(e) && !isTimerNote(e) {
			_, err = s.db.Exec(ctx, `UPDATE merged_chats SET last_room_id = $1
				WHERE merge_id IN (SELECT merge_id FROM merged_chat_rooms WHERE room_id = $1)
				  AND $2 >= COALESCE((SELECT last_ts FROM rooms WHERE room_id = merged_chats.last_room_id), 0)`,
				e.RoomID, e.TS.UnixMilli())
		}
		// Newer than every message the chat had: a new message, not a backfilled one (nor one from the same
		// millisecond as the newest).
		newest := e.TS.UnixMilli() > prevLastTS
		switch {
		case err != nil:
		case e.Sender != string(ids.Me):
			// The record that a call ended (was declined, dropped) is no news, nor is a timer change (Ruling 42): neither
			// brings the chat back or stops its auto-archive.
			if !isCallRecord(e) && !isTimerNote(e) {
				cameBack, err = s.newMessageFromOthers(ctx, e.RoomID, e.TS, newest)
			}
		case newest && e.Status != "queued" && e.Status != StatusWaiting && !isTimerNote(e):
			// My reply: with an enabled after_reply rule the chat is archived that long after it. A message held for
			// undo send, or waiting for its network, isn't one yet; its claim schedules it (releaseHeld), so Undo leaves
			// nothing behind. A note that I changed the timer isn't a reply (Ruling 40).
			err = s.scheduleArchive(ctx, e.RoomID, trigAfterReply, e.TS.UnixMilli())
		}
	case e.Type == "m.room.redaction" && e.Status != "failed":
		_, err = s.redact(ctx, e.RoomID, e.Content)
	}
	if err == nil && inserted {
		err = s.indexEvent(ctx, e)
	}
	if err != nil {
		return false, false, err
	}
	return inserted, cameBack, nil
}

// newMessageFromOthers is what a new message (message-like, not an edit) from someone else does to where its chat
// is, inside InsertEvent's transaction. It reports whether the chat came back from the archive.
//
// Inferred (inventory 01 §18): an archived chat comes back on a new message; low priority and hidden chats don't,
// so only archived_at is touched.
// Inferred: only a message from someone else brings an archived chat back (InsertEvent never calls this for mine),
// and only one sent after the chat was archived, so a backfilled older message leaves it where it is.
//
// newest says the message is newer than every message the chat had before it (strictly: one in the same
// millisecond as the newest doesn't count). Only such a message, the other person writing back, cancels a pending
// auto-archive (archive_due); a backfilled older one leaves it pending.
func (s *Store) newMessageFromOthers(ctx context.Context, roomID string, ts time.Time, newest bool) (bool, error) {
	if newest {
		if _, err := s.db.Exec(ctx, "DELETE FROM archive_due WHERE room_id=$1", roomID); err != nil {
			return false, err
		}
	}
	var archivedAt int64
	if err := s.db.QueryRow(ctx, "SELECT COALESCE((SELECT archived_at FROM room_prefs WHERE room_id=$1), 0)", roomID).Scan(&archivedAt); err != nil {
		return false, err
	}
	if archivedAt == 0 || ts.UnixMilli() <= archivedAt {
		return false, nil // not archived, or older than the archive: a backfill, not a new message
	}
	_, err := s.db.Exec(ctx, "UPDATE room_prefs SET archived_at=0 WHERE room_id=$1", roomID)
	return err == nil, err
}

// redactionTarget is the event a redaction's content deletes: content.redacts, "" when there is none.
func redactionTarget(content json.RawMessage) string {
	var c struct {
		Redacts string `json:"redacts"`
	}
	if json.Unmarshal(content, &c) != nil {
		return ""
	}
	return c.Redacts
}

// redact marks the event a redaction deletes, so it is no longer unread or the chat's latest message, and no longer
// searchable (the events_unindex_redacted trigger takes its doc out). If it was the latest, the chat goes back to
// the newest message that is left (or to none), as DeleteEvent does. If it was an edit, its message is re-indexed
// with the edit before it. A redaction of something we do not have, or with no target, changes nothing; found
// reports whether the target is here.
func (s *Store) redact(ctx context.Context, roomID string, content json.RawMessage) (found bool, err error) {
	target := redactionTarget(content)
	if target == "" {
		return false, nil
	}
	gone, err := scanEvent(s.db.QueryRow(ctx, "UPDATE events SET redacted=1 WHERE event_id=$1 AND room_id=$2 RETURNING "+eventCols,
		target, roomID))
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	if _, err = s.db.Exec(ctx, backfillLastEventSQL+" WHERE room_id=$1 AND last_event_id=$2", roomID, target); err != nil {
		return false, err
	}
	if isEdit(gone.Content) {
		return true, s.applyEdit(ctx, gone)
	}
	return true, nil
}

// redactedEarlier deals with a redaction of e that arrived before e did, inside InsertEvent's transaction, just
// after e is written: e is marked deleted as an in-order redaction marks it, and deleted reports it. InsertEvent
// then does nothing else a new event does (a deleted message is never the chat's latest, so it doesn't move the
// chat, bring it back from the archive or cancel a pending auto-archive), so it isn't unread, the chat's latest or
// searchable (indexEvent passes over a deleted message, and CurrentText over a deleted edit). The timeline hides it
// by the redaction event, as it does whatever the order.
func (s *Store) redactedEarlier(ctx context.Context, e Event) (deleted bool, err error) {
	res, err := s.db.Exec(ctx, earlierRedactionSQL, e.EventID, e.RoomID)
	if err != nil {
		return false, err
	}
	n, _ := res.RowsAffected()
	return n > 0, nil
}

// FailInterruptedSends turns every message still pending from an earlier run into a failed one, with
// ReasonMayHaveBeenSent. Run it once at engine start, before anything is served: a pending row then is one
// whose send the last engine never heard back about, so it may or may not have gone. Nothing is sent again
// unasked; the person can Retry or Delete it. A held message still queued (its window hadn't ended, or it ended
// while the engine was down) was never handed over, so it is left for the outbox (ClaimDue), and so is a message
// still waiting for its network (ClaimWaiting): neither is pending.
//
// Each failure keeps SetStatus's rules, in one transaction (Ruling 4): a failed edit no longer counts, and a
// failed unsend of mine puts its message back, so neither looks done while the network may never have had it. It
// returns how many rows it changed, and publishes nothing (no one is subscribed yet).
func (s *Store) FailInterruptedSends(ctx context.Context) (int64, error) {
	var failed []Event
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		var err error
		failed, err = s.queryEvents(ctx, "UPDATE events SET status='failed', status_reason=$1 WHERE status='pending' RETURNING "+eventCols,
			ReasonMayHaveBeenSent)
		if err != nil {
			return err
		}
		// Every interrupted send is failed before any is put back: unredact then sees an interrupted second unsend
		// of the same message as failed too, as it would have after two SetStatus calls.
		for _, e := range failed {
			if _, err = s.statusChanged(ctx, e, "pending"); err != nil {
				return err
			}
		}
		return nil
	})
	if err != nil {
		return 0, err
	}
	return int64(len(failed)), nil
}

// ReasonMayHaveBeenSent is the status_reason of a message whose send was cut off by the engine stopping: the
// network may have taken it. The app shows its own wording for it.
const ReasonMayHaveBeenSent = "may have been sent"

// isMessageLike reports whether an event can be a room's latest message: a message, sticker, encrypted placeholder
// or poll (its start) that is not an edit of an earlier message. (SQL twin: messageLikeTypes with notEditSQL.)
func isMessageLike(typ string, content json.RawMessage) bool {
	switch typ {
	case "m.room.message", "m.sticker", "m.room.encrypted", pollStartType:
		return !isEdit(content)
	}
	return false
}

// isEdit reports whether content replaces an earlier message (m.relates_to.rel_type = m.replace). Content that
// is not JSON is not an edit. (SQL twin: notEditSQL.)
func isEdit(content json.RawMessage) bool {
	var c struct {
		RelatesTo struct {
			RelType string `json:"rel_type"`
		} `json:"m.relates_to"`
	}
	return json.Unmarshal(content, &c) == nil && c.RelatesTo.RelType == "m.replace"
}

const eventCols = "room_id, event_id, sender, type, state_key, content, ts, status, status_reason, seq, deleted_for_me, expires_at"

// eventRow is where a row of eventCols is scanned to: dest, in eventCols' order, then event.
type eventRow struct {
	e       Event
	content string
	ts      int64
	expires sql.NullInt64
}

func (r *eventRow) dest() []any {
	return []any{
		&r.e.RoomID, &r.e.EventID, &r.e.Sender, &r.e.Type, &r.e.StateKey, &r.content, &r.ts, &r.e.Status,
		&r.e.StatusReason, &r.e.Seq, &r.e.DeletedForMe, &r.expires,
	}
}

func (r *eventRow) event() Event {
	e := r.e
	e.Content, e.TS = json.RawMessage(r.content), time.UnixMilli(r.ts)
	if r.expires.Valid {
		e.ExpiresAt = time.UnixMilli(r.expires.Int64)
	}
	return e
}

func scanEvent(row dbutil.Scannable) (Event, error) {
	var r eventRow
	err := row.Scan(r.dest()...)
	return r.event(), err
}

func (s *Store) GetEvent(ctx context.Context, eventID string) (Event, bool, error) {
	e, err := scanEvent(s.db.QueryRow(ctx, "SELECT "+eventCols+" FROM events WHERE event_id=$1", eventID))
	if errors.Is(err, sql.ErrNoRows) {
		return Event{}, false, nil
	}
	return s.served(ctx, e), err == nil, err
}

func (s *Store) Events(ctx context.Context, roomID string, limit int) ([]Event, error) {
	rows, err := s.db.Query(ctx, "SELECT "+eventCols+" FROM events WHERE room_id=$1 ORDER BY ts DESC, seq DESC LIMIT $2", roomID, limit)
	if err != nil {
		return nil, err
	}
	var out []Event
	for rows.Next() {
		e, err := scanEvent(rows)
		if err != nil {
			rows.Close()
			return nil, err
		}
		out = append(out, e)
	}
	if err := errors.Join(rows.Err(), rows.Close()); err != nil {
		return nil, err
	}
	return s.serveAll(ctx, out), nil
}

// SetStatus records how a message I sent is doing (pending, sent or failed, with the network's reason), and keeps
// what it changed true, in the same transaction: a change the network refuses never looks done on this Mac.
//
//   - An edit that fails no longer counts (currentEditSQL), so its message is re-indexed with the newest edit that
//     hasn't failed; one that stops being failed (a Retry puts it back to pending) counts again.
//   - My unsend (my redaction) that fails puts its message back (unredact), and the chat gets a "room" change; one
//     that stops being failed deletes it again (redact).
//
// The change feed gets a "status" change for the event. An unknown event is sql.ErrNoRows.
func (s *Store) SetStatus(ctx context.Context, eventID, status, reason string) error {
	var e Event
	var roomChanged bool
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		var was string
		if err := s.db.QueryRow(ctx, "SELECT status FROM events WHERE event_id=$1", eventID).Scan(&was); err != nil {
			return err
		}
		var err error
		e, err = scanEvent(s.db.QueryRow(ctx, "UPDATE events SET status=$2, status_reason=$3 WHERE event_id=$1 RETURNING "+eventCols,
			eventID, status, reason))
		if err != nil {
			return err
		}
		roomChanged, err = s.statusChanged(ctx, e, was)
		return err
	})
	if err != nil {
		return err
	}
	s.publish(Change{Kind: "status", RoomID: e.RoomID, EventID: eventID, Seq: e.Seq})
	if roomChanged {
		s.publish(Change{Kind: "room", RoomID: e.RoomID})
	}
	return nil
}

// statusChanged keeps true what event e's change of status (from was to e.Status) changed, inside the transaction
// that wrote it: SetStatus's rules, which FailInterruptedSends keeps too. Going into or out of failed, an edit
// re-indexes its message (currentEditSQL counts only edits that haven't failed), and my unsend puts its message back
// (unredact) or deletes it again (redact). roomChanged reports whether the chat's message came back or went.
func (s *Store) statusChanged(ctx context.Context, e Event, was string) (roomChanged bool, err error) {
	failed, wasFailed := e.Status == "failed", was == "failed"
	switch {
	case failed == wasFailed:
	case isEdit(e.Content):
		err = s.applyEdit(ctx, e)
	case e.Type == "m.room.redaction" && e.Sender == string(ids.Me) && failed:
		roomChanged, err = s.unredact(ctx, e.RoomID, redactionTarget(e.Content))
	case e.Type == "m.room.redaction" && e.Sender == string(ids.Me):
		roomChanged, err = s.redact(ctx, e.RoomID, e.Content)
	}
	return roomChanged, err
}

// DeleteEvent forgets one event. If it was the chat's latest message, the chat goes back to the newest message
// that is left (or to none), so the inbox does not keep pointing at something that is gone. Its search doc goes
// with it (the events_unindex trigger), and if it was an edit its message is re-indexed with the edit before it.
// The change feed gets a "status" change for it, which tells a client to re-read that chat. An unknown event is
// not an error.
func (s *Store) DeleteEvent(ctx context.Context, eventID string) error {
	var roomID string
	var seq int64
	found := false
	err := s.db.DoTxn(ctx, nil, func(ctx context.Context) error {
		gone, err := scanEvent(s.db.QueryRow(ctx, "DELETE FROM events WHERE event_id=$1 RETURNING "+eventCols, eventID))
		if errors.Is(err, sql.ErrNoRows) {
			return nil
		}
		if err != nil {
			return err
		}
		found, roomID, seq = true, gone.RoomID, gone.Seq
		if _, err = s.db.Exec(ctx, backfillLastEventSQL+" WHERE room_id=$1 AND last_event_id=$2", roomID, eventID); err != nil {
			return err
		}
		if isEdit(gone.Content) {
			return s.applyEdit(ctx, gone)
		}
		return nil
	})
	if err == nil && found {
		s.publish(Change{Kind: "status", RoomID: roomID, EventID: eventID, Seq: seq})
	}
	return err
}

// SetRead records that I read roomID up to eventID on another device, as the network reports it. It is only ever
// my own read: other people's receipts are SetReceipt's. The marker keeps the target event's own (ts, seq), not
// the time of the receipt, so a later receipt for an older message does not mark newer ones read; for an event
// we do not have, receiptTS stands in. Like the local marker it only moves forward.
//
// A read that moves the marker to or past the message the chat is marked unread from (SetUnreadFrom) clears that
// mark, in the same transaction, and publishes a "room" change for it (Ruling 6): I have read that message since. A
// read naming an event the store doesn't have compares on the receipt's own time alone (as the marker does), so one
// in the same millisecond as the marked message, or later, clears the mark: it leans toward clearing.
//
// A read from another device reads the chat's threads up to it too (readThreadsFromAnotherDevice).
func (s *Store) SetRead(ctx context.Context, roomID, eventID string, receiptTS time.Time) error {
	cleared := false
	_, err := s.advanceMarkerThen(ctx, "reads", roomID, eventID, receiptTS, func(ctx context.Context, ts, seq int64) error {
		res, err := s.db.Exec(ctx, `UPDATE room_prefs SET unread_from_ts=0, unread_from_seq=0
			WHERE room_id=$1 AND unread_from_ts > 0 AND (unread_from_ts, unread_from_seq) <= ($2, $3)`, roomID, ts, seq)
		if err != nil {
			return err
		}
		n, _ := res.RowsAffected()
		cleared = n > 0
		return s.readThreadsFromAnotherDevice(ctx, roomID, eventID, position{ts, seq})
	})
	if err == nil && cleared {
		s.publish(Change{Kind: "room", RoomID: roomID})
	}
	return err
}

// LoginState is one login's bridge state, as the bridge sent it (status.BridgeState). LoginID "" is the bridge's
// own state, which belongs to no login (UNCONFIGURED before any account is linked).
type LoginState struct {
	LoginID string
	State   json.RawMessage
}

// SetLoginState keeps a login's latest bridge state, under its network and its login ID (the state's remote_id; ""
// for the bridge's own), and publishes a "bridge" change for the network. Each login keeps its own: one login's
// state never replaces another's (Review Focus 5).
func (s *Store) SetLoginState(ctx context.Context, network, loginID string, state json.RawMessage) error {
	_, err := s.db.Exec(ctx, `INSERT OR REPLACE INTO login_state (network, login_id, state) VALUES ($1,$2,$3)`,
		network, loginID, string(state))
	if err == nil {
		s.NetworkChanged(network)
	}
	return err
}

// LoginStates lists a network's login states: the bridge's own ("") first, then by login ID.
func (s *Store) LoginStates(ctx context.Context, network string) ([]LoginState, error) {
	rows, err := s.db.Query(ctx, "SELECT login_id, state FROM login_state WHERE network=$1 ORDER BY login_id", network)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []LoginState
	for rows.Next() {
		var l LoginState
		var st string
		if err := rows.Scan(&l.LoginID, &st); err != nil {
			return nil, err
		}
		l.State = json.RawMessage(st)
		out = append(out, l)
	}
	return out, rows.Err()
}

// PruneLoginStates drops the states of network's logins that aren't in keep (the accounts its bridge has), so an
// account the bridge deleted (signed out from the network's own side) leaves no row to be counted as an account at the
// next launch, while the network is still starting. The bridge's own state ("") always stays. It answers how many it
// dropped, and publishes a "bridge" change for the network when that is any.
func (s *Store) PruneLoginStates(ctx context.Context, network string, keep []string) (int, error) {
	if keep == nil {
		keep = []string{}
	}
	ids, err := json.Marshal(keep)
	if err != nil {
		return 0, err
	}
	res, err := s.db.Exec(ctx, `DELETE FROM login_state WHERE network=$1 AND login_id <> ''
		AND login_id NOT IN (SELECT value FROM json_each($2))`, network, string(ids))
	if err != nil {
		return 0, err
	}
	n, _ := res.RowsAffected()
	if n > 0 {
		s.NetworkChanged(network)
	}
	return int(n), nil
}

// NetworkChanged tells subscribers something about a network's accounts changed that the store keeps no row for (a
// network starting, say): it publishes a "bridge" change for it, and the app reads the accounts again.
func (s *Store) NetworkChanged(network string) {
	s.publish(Change{Kind: "bridge", RoomID: network})
}

// SpacesChanged tells subscribers the spaces may have changed for a reason the store keeps no row for (a network's
// bridge coming up, which gives its account a space): it publishes a "spaces" change, and the app reads them again.
func (s *Store) SpacesChanged() {
	s.publish(Change{Kind: "spaces"})
}

// MarkMediaPlayed records that a voice note or view-once media item was played/opened.
// When the event is view-once media, its blob is deleted from the media store unless another event references the same hash.
func (s *Store) MarkMediaPlayed(ctx context.Context, roomID, eventID string, playedTS int64) error {
	_, err := s.db.Exec(ctx, `
		INSERT INTO media_played (room_id, event_id, played_ts) VALUES (?, ?, ?)
		ON CONFLICT(room_id, event_id) DO UPDATE SET played_ts = excluded.played_ts
	`, roomID, eventID, playedTS)
	if err != nil {
		return err
	}
	s.CleanupPlayedViewOnceMedia(ctx, roomID, eventID, s.getMediaStore())
	if roomID != "" {
		s.publish(Change{Kind: "status", RoomID: roomID, EventID: eventID})
	}
	return nil
}

// IsMediaPlayed returns whether (roomID, eventID) has been marked played.
func (s *Store) IsMediaPlayed(ctx context.Context, roomID, eventID string) (bool, error) {
	var exists int
	err := s.db.QueryRow(ctx, `SELECT 1 FROM media_played WHERE room_id = ? AND event_id = ?`, roomID, eventID).Scan(&exists)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}
	return exists == 1, err
}

// MediaPlayedSet returns the subset of eventIDs in roomID (or any room when roomID is "") that have been marked played.
func (s *Store) MediaPlayedSet(ctx context.Context, roomID string, eventIDs []string) (map[string]bool, error) {
	out := make(map[string]bool, len(eventIDs))
	if len(eventIDs) == 0 {
		return out, nil
	}
	placeholders := strings.Repeat("?,", len(eventIDs))
	placeholders = placeholders[:len(placeholders)-1]
	var (
		query string
		args  []any
	)
	if roomID != "" {
		query = `SELECT event_id FROM media_played WHERE room_id = ? AND event_id IN (` + placeholders + `)`
		args = make([]any, 0, len(eventIDs)+1)
		args = append(args, roomID)
	} else {
		query = `SELECT event_id FROM media_played WHERE event_id IN (` + placeholders + `)`
		args = make([]any, 0, len(eventIDs))
	}
	for _, id := range eventIDs {
		args = append(args, id)
	}
	rows, err := s.db.Query(ctx, query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			return nil, err
		}
		out[id] = true
	}
	return out, rows.Err()
}
