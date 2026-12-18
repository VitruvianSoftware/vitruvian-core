// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package networks

import (
	"context"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/url"
	"path/filepath"
	"slices"
	"sync"
	"sync/atomic"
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
	"go.mau.fi/mautrix-discord/pkg/discordtransport"
	"go.mau.fi/mautrix-discord/pkg/remoteauth"
	"go.mau.fi/util/exhttp"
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

	h, err := host.Start(ctx, dir, "discord", s, &media.Store{Dir: filepath.Join(dir, "media")}, &discord.DiscordConnector{}, zerolog.Nop())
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
	gatewayClient := &http.Client{
		Transport: &rewriteDiscordTransport{base: baseTransport, target: tsURL},
	}
	dc.Session.Client = &http.Client{
		Timeout:   5 * time.Second,
		Transport: &rewriteDiscordTransport{base: baseTransport, target: tsURL},
	}
	dc.Session.GatewayHTTPClient = gatewayClient
	dc.Session.SetGatewayURL("ws://" + tsURL.Host + "/gateway/")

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

type parsedClientHello struct {
	extensions map[uint16][]byte
	alpn       []string
	groups     []uint16
}

func parseClientHelloRecord(t *testing.T, record []byte) parsedClientHello {
	t.Helper()
	require.GreaterOrEqual(t, len(record), 9)
	require.Equal(t, byte(0x16), record[0], "expected TLS handshake record")
	body := record[5:]
	require.Equal(t, byte(0x01), body[0], "expected TLS ClientHello message")
	pos := 4 + 2 + 32 // msg header + legacy version + random
	require.Less(t, pos, len(body))
	sidLen := int(body[pos])
	pos += 1 + sidLen
	require.Less(t, pos+2, len(body))
	csLen := int(binary.BigEndian.Uint16(body[pos : pos+2]))
	pos += 2 + csLen
	require.Less(t, pos, len(body))
	compLen := int(body[pos])
	pos += 1 + compLen
	require.LessOrEqual(t, pos+2, len(body))
	extTotal := int(binary.BigEndian.Uint16(body[pos : pos+2]))
	pos += 2
	require.LessOrEqual(t, pos+extTotal, len(body))

	out := parsedClientHello{extensions: make(map[uint16][]byte)}
	end := pos + extTotal
	for pos < end {
		require.LessOrEqual(t, pos+4, end)
		extType := binary.BigEndian.Uint16(body[pos : pos+2])
		extLen := int(binary.BigEndian.Uint16(body[pos+2 : pos+4]))
		pos += 4
		require.LessOrEqual(t, pos+extLen, end)
		extData := body[pos : pos+extLen]
		out.extensions[extType] = extData
		pos += extLen
	}

	if alpnData, ok := out.extensions[0x0010]; ok {
		require.GreaterOrEqual(t, len(alpnData), 2)
		listLen := int(binary.BigEndian.Uint16(alpnData[:2]))
		p := 2
		for p < 2+listLen && p < len(alpnData) {
			n := int(alpnData[p])
			p++
			require.LessOrEqual(t, p+n, len(alpnData))
			out.alpn = append(out.alpn, string(alpnData[p:p+n]))
			p += n
		}
	}
	if groupsData, ok := out.extensions[0x000a]; ok {
		require.GreaterOrEqual(t, len(groupsData), 2)
		listLen := int(binary.BigEndian.Uint16(groupsData[:2]))
		for p := 2; p+1 < 2+listLen && p+1 < len(groupsData); p += 2 {
			out.groups = append(out.groups, binary.BigEndian.Uint16(groupsData[p:p+2]))
		}
	}
	return out
}

func TestDiscordGatewayTLSMatchesAutoChromeAndDropsALPS(t *testing.T) {
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	require.NoError(t, err)
	defer ln.Close()

	helloCh := make(chan []byte, 1)
	go func() {
		conn, acceptErr := ln.Accept()
		if acceptErr != nil {
			return
		}
		defer conn.Close()
		_ = conn.SetReadDeadline(time.Now().Add(5 * time.Second))
		var hdr [5]byte
		if _, rerr := io.ReadFull(conn, hdr[:]); rerr != nil {
			return
		}
		recLen := int(binary.BigEndian.Uint16(hdr[3:5]))
		rec := make([]byte, 5+recLen)
		copy(rec[:5], hdr[:])
		if _, rerr := io.ReadFull(conn, rec[5:]); rerr != nil {
			return
		}
		helloCh <- rec
	}()

	client, err := discordtransport.CompileGatewayClient(exhttp.ClientSettings{}, discordtransport.TransportOptions{})
	require.NoError(t, err)

	req, err := http.NewRequest(http.MethodGet, "https://"+ln.Addr().String()+"/?v=9&encoding=json", nil)
	require.NoError(t, err)
	_, _ = client.Do(req)

	var rawHello []byte
	select {
	case rawHello = <-helloCh:
	case <-time.After(5 * time.Second):
		t.Fatal("timed out waiting for gateway ClientHello")
	}

	parsed := parseClientHelloRecord(t, rawHello)
	require.Equal(t, []string{"http/1.1"}, parsed.alpn, "gateway WebSocket ClientHello must advertise only http/1.1")
	require.NotContains(t, parsed.extensions, uint16(0x4469), "old ALPS extension must be stripped when offering http/1.1")
	require.NotContains(t, parsed.extensions, uint16(0x44cd), "new ALPS extension (HelloChrome_Auto) must be stripped when offering http/1.1")
	require.True(t, slices.Contains(parsed.groups, uint16(utls.X25519MLKEM768)),
		"gateway ClientHello must match HelloChrome_Auto (including X25519MLKEM768) rather than stale HelloChrome_120")
}

func TestDiscordRemoteAuthTicketRedemptionSendsChromeUserHeaders(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()

	var (
		mu          sync.Mutex
		loginHeader http.Header
		clientPub   *rsa.PublicKey
		tsURL       *url.URL
	)

	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/ra":
			conn, err := websocket.Accept(w, r, &websocket.AcceptOptions{InsecureSkipVerify: true})
			if err != nil {
				return
			}
			defer conn.CloseNow()

			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op":                 "hello",
				"timeout_ms":         60000,
				"heartbeat_interval": 30000,
			}); err != nil {
				return
			}

			var initPkt struct {
				OP               string `json:"op"`
				EncodedPublicKey string `json:"encoded_public_key"`
			}
			if err := wsjson.Read(r.Context(), conn, &initPkt); err != nil || initPkt.OP != "init" {
				return
			}
			pubRaw, err := base64.RawStdEncoding.DecodeString(initPkt.EncodedPublicKey)
			if err != nil {
				return
			}
			parsedPub, err := x509.ParsePKIXPublicKey(pubRaw)
			if err != nil {
				return
			}
			rsaPub, ok := parsedPub.(*rsa.PublicKey)
			if !ok {
				return
			}
			mu.Lock()
			clientPub = rsaPub
			mu.Unlock()

			nonce := []byte("synthetic-nonce-bytes-1234567890")
			encNonce, err := rsa.EncryptOAEP(sha256.New(), rand.Reader, rsaPub, nonce, nil)
			if err != nil {
				return
			}
			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op":              "nonce_proof",
				"encrypted_nonce": base64.StdEncoding.EncodeToString(encNonce),
			}); err != nil {
				return
			}

			var proofPkt struct {
				OP    string `json:"op"`
				Proof string `json:"proof"`
			}
			if err := wsjson.Read(r.Context(), conn, &proofPkt); err != nil || proofPkt.OP != "nonce_proof" {
				return
			}
			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op":          "pending_remote_init",
				"fingerprint": "synthetic-fingerprint",
			}); err != nil {
				return
			}
			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op":     "pending_login",
				"ticket": "synthetic-ticket",
			}); err != nil {
				return
			}
			for {
				if _, _, err := conn.Read(r.Context()); err != nil {
					return
				}
			}
		case "/channels/@me":
			w.Header().Set("Content-Type", "text/html")
			_, _ = fmt.Fprintf(w, `<html><script>window.GLOBAL_ENV={API_VERSION:9,GATEWAY_ENDPOINT:'ws://%s/gateway',};</script><script src="/assets/web.0123456789abcdef.js"></script></html>`, tsURL.Host)
		case "/assets/web.0123456789abcdef.js":
			w.Header().Set("Content-Type", "application/javascript")
			_, _ = w.Write([]byte(`build_number:"667999"`))
		case "/api/v9/users/@me/remote-auth/login":
			mu.Lock()
			loginHeader = r.Header.Clone()
			pub := clientPub
			mu.Unlock()
			encToken, err := rsa.EncryptOAEP(sha256.New(), rand.Reader, pub, []byte("remote-auth-synthetic-token"), nil)
			if err != nil {
				http.Error(w, err.Error(), http.StatusInternalServerError)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(map[string]string{
				"encrypted_token": base64.StdEncoding.EncodeToString(encToken),
			})
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()

	var err error
	tsURL, err = url.Parse(srv.URL)
	require.NoError(t, err)

	baseTransport := srv.Client().Transport
	if baseTransport == nil {
		baseTransport = http.DefaultTransport
	}
	restClient := &http.Client{
		Timeout:   5 * time.Second,
		Transport: &rewriteDiscordTransport{base: baseTransport, target: tsURL},
	}

	client, err := remoteauth.New(srv.Client(), restClient)
	require.NoError(t, err)
	client.URL = "ws://" + tsURL.Host + "/ra"

	qrChan := make(chan string, 1)
	doneChan := make(chan struct{})
	require.NoError(t, client.Dial(ctx, qrChan, doneChan))

	select {
	case qrURL := <-qrChan:
		require.Equal(t, "https://discordapp.com/ra/synthetic-fingerprint", qrURL)
	case <-ctx.Done():
		t.Fatal("timed out waiting for QR URL")
	}

	select {
	case <-doneChan:
	case <-ctx.Done():
		t.Fatal("timed out waiting for remoteauth completion")
	}

	user, err := client.Result()
	require.NoError(t, err)
	require.Equal(t, "remote-auth-synthetic-token", user.Token)

	mu.Lock()
	gotHeader := loginHeader
	mu.Unlock()
	require.NotNil(t, gotHeader)
	require.Equal(t, discordgo.DroidBrowserUserAgent, gotHeader.Get("User-Agent"))
	require.NotContains(t, gotHeader.Get("User-Agent"), "DiscordBot")
	require.NotEmpty(t, gotHeader.Get("Sec-Ch-Ua"))
	require.NotEmpty(t, gotHeader.Get("X-Super-Properties"))
	require.Empty(t, gotHeader.Get("Authorization"))
}

func TestDiscordReloginDisconnectsPreviousSession(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()

	var (
		connCount   atomic.Int32
		firstOpened = make(chan struct{})
		firstClosed = make(chan struct{})
		tsURL       *url.URL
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
			id := connCount.Add(1)
			conn, err := websocket.Accept(w, r, &websocket.AcceptOptions{InsecureSkipVerify: true})
			if err != nil {
				return
			}
			defer func() {
				conn.CloseNow()
				if id == 1 {
					close(firstClosed)
				}
			}()

			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op": 10,
				"d":  map[string]any{"heartbeat_interval": 60000},
			}); err != nil {
				return
			}
			var frame struct {
				Op int `json:"op"`
			}
			if err := wsjson.Read(r.Context(), conn, &frame); err != nil || frame.Op != 2 {
				return
			}
			// Send RESUMED rather than READY so discordgo completes Open() and keeps the
			// gateway WebSocket live without spawning unawaited beginFullSync goroutines
			// that would race with bridgev2.User.NewLogin mutating UserLogin in place.
			if err := wsjson.Write(r.Context(), conn, map[string]any{
				"op": 0,
				"s":  1,
				"t":  "RESUMED",
				"d":  map[string]any{},
			}); err != nil {
				return
			}
			// Wait for discordgo's initial heartbeat frame so its heartbeat goroutine
			// is parked on ticker/listening before Disconnect() closes the socket.
			var hb struct {
				Op int `json:"op"`
			}
			if err := wsjson.Read(r.Context(), conn, &hb); err != nil {
				return
			}
			if id == 1 {
				close(firstOpened)
			}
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

	h, err := host.Start(ctx, dir, "discord", s, &media.Store{Dir: filepath.Join(dir, "media")}, &discord.DiscordConnector{}, zerolog.Nop())
	require.NoError(t, err)
	defer h.Stop()
	waitForPostStart(t, h)

	user, err := h.Me(ctx)
	require.NoError(t, err)

	login1, err := user.NewLogin(ctx, &database.UserLogin{
		ID:         "discord-user-1",
		RemoteName: "tester",
		Metadata: &discordid.UserLoginMetadata{
			Token:            "token-1",
			HeartbeatSession: discordgo.NewHeartbeatSession(),
		},
	}, &bridgev2.NewLoginParams{DeleteOnConflict: true})
	require.NoError(t, err)

	dc1 := login1.Client.(*discord.DiscordClient)
	baseTransport := srv.Client().Transport
	if baseTransport == nil {
		baseTransport = http.DefaultTransport
	}
	dc1.Session.Client = &http.Client{
		Timeout:   5 * time.Second,
		Transport: &rewriteDiscordTransport{base: baseTransport, target: tsURL},
	}
	dc1.Session.GatewayHTTPClient = &http.Client{
		Transport: &rewriteDiscordTransport{base: baseTransport, target: tsURL},
	}
	dc1.Session.ShouldReconnectOnError = false
	dc1.Session.SetGatewayURL("ws://" + tsURL.Host + "/gateway/")
	dc1.Connect(ctx)

	select {
	case <-firstOpened:
	case <-ctx.Done():
		t.Fatal("timed out waiting for initial gateway connection")
	}

	require.Eventually(t, func() bool {
		states, err := s.LoginStates(ctx, "discord")
		if err != nil {
			return false
		}
		for _, ls := range states {
			if ls.LoginID != "discord-user-1" {
				continue
			}
			var st struct {
				StateEvent string `json:"state_event"`
			}
			if json.Unmarshal(ls.State, &st) == nil && st.StateEvent == "CONNECTED" {
				return true
			}
		}
		return false
	}, 5*time.Second, 10*time.Millisecond, "initial login must finish reporting CONNECTED before relogin")

	login2, err := user.NewLogin(ctx, &database.UserLogin{
		ID:         "discord-user-1",
		RemoteName: "tester",
		Metadata: &discordid.UserLoginMetadata{
			Token:            "token-2",
			HeartbeatSession: discordgo.NewHeartbeatSession(),
		},
	}, &bridgev2.NewLoginParams{DeleteOnConflict: true})
	require.NoError(t, err)
	defer login2.Client.(*discord.DiscordClient).Disconnect()

	select {
	case <-firstClosed:
	case <-time.After(3 * time.Second):
		t.Fatal("expected relogin LoadUserLogin to disconnect the previous DiscordClient session")
	}
}
