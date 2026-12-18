// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package networks

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/bwmarrin/discordgo"
	"github.com/coder/websocket"
	"github.com/coder/websocket/wsjson"
	utls "github.com/refraction-networking/utls"
	"github.com/rs/zerolog"
	"github.com/stretchr/testify/require"
	discord "go.mau.fi/mautrix-discord/pkg/connector"
	"go.mau.fi/mautrix-discord/pkg/discordid"
	"maunium.net/go/mautrix/bridgev2"
	"maunium.net/go/mautrix/bridgev2/database"

	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/host"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/media"
	"github.com/VitruvianSoftware/vitruvian-courier/engine/internal/store"
)

type rewriteDiscordTransport struct {
	base   http.RoundTripper
	target *url.URL
}

func (t *rewriteDiscordTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	clone := req.Clone(req.Context())
	clone.URL.Scheme = t.target.Scheme
	clone.URL.Host = t.target.Host
	return t.base.RoundTrip(clone)
}

func TestDiscordWebClientIdentityMatchesCurrentWebAndTLS(t *testing.T) {
	require.GreaterOrEqual(t, discordgo.DroidClientBuildNumber(), 667580,
		"discord user sessions must not identify with the stale Feb 2026 build 497254")
	require.Equal(t, utls.HelloChrome_Auto.Version, discordgo.DroidBrowserMajorVersion,
		"HTTP Chrome major version must match the uTLS Chrome ClientHello version")

	secChUa := discordgo.DroidBaseHeaders["Sec-Ch-Ua"]
	require.Contains(t, secChUa, fmt.Sprintf(`"Chromium";v="%s"`, utls.HelloChrome_Auto.Version))
	require.Contains(t, secChUa, fmt.Sprintf(`"Google Chrome";v="%s"`, utls.HelloChrome_Auto.Version))

	sess, err := discordgo.New("synthetic-user-token")
	require.NoError(t, err)
	sess.UpdateUserHeaders()

	require.Equal(t, 1767421, sess.Identify.Capabilities)
	props, ok := sess.Identify.Properties.(discordgo.UserIdentifyProperties)
	require.True(t, ok, "expected UserIdentifyProperties on user session")
	require.True(t, props.IsFastConnect)
	require.Equal(t, discordgo.DroidClientBuildNumber(), props.ClientBuildNumber)
	require.Equal(t, utls.HelloChrome_Auto.Version+".0.0.0", props.BrowserVersion)
}

func TestDiscordReadyRefreshedTokenUpdatesSessionAndPersists(t *testing.T) {
	ctx := context.Background()

	type capturedIdentify struct {
		Capabilities int            `json:"capabilities"`
		Token        string         `json:"token"`
		Properties   map[string]any `json:"properties"`
	}

	var (
		mu       sync.Mutex
		identify *capturedIdentify
		tsURL    *url.URL
	)

	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/channels/@me":
			wsURL := "ws://" + tsURL.Host + "/gateway"
			w.Header().Set("Content-Type", "text/html")
			_, _ = fmt.Fprintf(w, `<html><script>window.GLOBAL_ENV={API_VERSION:9,GATEWAY_ENDPOINT:'%s',};</script><script src="/assets/web.0123456789abcdef.js"></script></html>`, wsURL)
		case "/assets/web.0123456789abcdef.js":
			w.Header().Set("Content-Type", "application/javascript")
			_, _ = w.Write([]byte(`build_number:"667999"`))
		case "/gateway", "/gateway/":
			conn, err := websocket.Accept(w, r, &websocket.AcceptOptions{InsecureSkipVerify: true})
			if err != nil {
				return
			}
			defer conn.CloseNow()

			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op": 10,
				"d":  map[string]any{"heartbeat_interval": 60000},
			}); err != nil {
				return
			}

			var frame struct {
				Op int             `json:"op"`
				D  json.RawMessage `json:"d"`
			}
			if err := wsjson.Read(r.Context(), conn, &frame); err != nil || frame.Op != 2 {
				return
			}
			var got capturedIdentify
			if err := json.Unmarshal(frame.D, &got); err == nil {
				mu.Lock()
				identify = &got
				mu.Unlock()
			}

			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op": 0,
				"s":  1,
				"t":  "READY",
				"d": map[string]any{
					"v":                  9,
					"session_id":         "test-session-1",
					"resume_gateway_url": "ws://" + tsURL.Host + "/gateway",
					"auth_token":         "new-rotated-token",
					"user":               map[string]any{"id": "1234567890", "username": "tester"},
					"guilds":             []any{},
					"private_channels":   []any{},
				},
			}); err != nil {
				return
			}

			// Keep reading until the client or server closes the test connection.
			for {
				if _, _, err := conn.Read(r.Context()); err != nil {
					return
				}
			}
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()

	var err error
	tsURL, err = url.Parse(srv.URL)
	require.NoError(t, err)

	dir := t.TempDir()
	s, err := store.Open(filepath.Join(dir, "courier.db"))
	require.NoError(t, err)
	defer s.Close()

	h, err := host.Start(ctx, dir, "discord", s, &media.Store{Dir: filepath.Join(dir, "media")}, &discord.DiscordConnector{}, zerolog.New(zerolog.NewTestWriter(t)))
	require.NoError(t, err)
	defer h.Stop()
	waitForPostStart(t, h)

	user, err := h.Me(ctx)
	require.NoError(t, err)

	login, err := user.NewLogin(ctx, &database.UserLogin{
		ID:         "discord-user-1",
		RemoteName: "tester",
		Metadata: &discordid.UserLoginMetadata{
			Token:            "old-token",
			HeartbeatSession: discordgo.NewHeartbeatSession(),
		},
	}, &bridgev2.NewLoginParams{DeleteOnConflict: true})
	require.NoError(t, err)

	dc, ok := login.Client.(*discord.DiscordClient)
	require.True(t, ok)
	require.NotNil(t, dc.Session)

	baseTransport := srv.Client().Transport
	if baseTransport == nil {
		baseTransport = http.DefaultTransport
	}
	dc.Session.Client = &http.Client{
		Timeout:   5 * time.Second,
		Transport: &rewriteDiscordTransport{base: baseTransport, target: tsURL},
	}
	dc.Session.GatewayHTTPClient = srv.Client()

	dc.Connect(ctx)
	defer dc.Disconnect()

	require.Eventually(t, func() bool {
		reloaded, err := h.Bridge.DB.UserLogin.GetByID(ctx, login.ID)
		if err != nil || reloaded == nil {
			return false
		}
		meta, ok := reloaded.Metadata.(*discordid.UserLoginMetadata)
		return ok && meta.Token == "new-rotated-token"
	}, 5*time.Second, 20*time.Millisecond, "READY.auth_token must be persisted into UserLogin metadata")

	require.Equal(t, "new-rotated-token", dc.Session.Token)
	require.Equal(t, "new-rotated-token", dc.Session.Identify.Token)
	require.Equal(t, "new-rotated-token", login.Metadata.(*discordid.UserLoginMetadata).Token)

	mu.Lock()
	gotIdentify := identify
	mu.Unlock()
	require.NotNil(t, gotIdentify)
	require.Equal(t, "old-token", gotIdentify.Token)
	require.Equal(t, 1767421, gotIdentify.Capabilities)
	require.Equal(t, float64(667999), gotIdentify.Properties["client_build_number"])
	require.Equal(t, true, gotIdentify.Properties["is_fast_connect"])
	require.Contains(t, gotIdentify.Properties, "device_model_name")
	require.NotContains(t, gotIdentify.Properties, "launch_signature")
	require.NotContains(t, gotIdentify.Properties, "client_app_state")
	require.NotContains(t, gotIdentify.Properties, "gateway_connect_reasons")
}
