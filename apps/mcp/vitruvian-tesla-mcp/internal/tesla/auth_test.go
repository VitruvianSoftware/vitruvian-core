// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package tesla

import (
	"context"
	"crypto/sha256"
	"encoding/base64"
	"errors"
	"net/http"
	"net/http/httptest"
	"net/url"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

var testConfig = Config{ClientID: "client-123", Region: RegionNA, Domain: "example.com"}

func TestPKCEChallengeIsS256OfVerifier(t *testing.T) {
	p, err := NewPKCE()
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256([]byte(p.Verifier))
	if p.Challenge != base64.RawURLEncoding.EncodeToString(sum[:]) {
		t.Fatal("challenge is not the S256 hash of the verifier")
	}
	q, _ := NewPKCE()
	if p.Verifier == q.Verifier {
		t.Fatal("two verifiers are equal")
	}
}

func TestLoginURL(t *testing.T) {
	u, err := url.Parse(OAuth{}.LoginURL(testConfig, "st4te", PKCE{Challenge: "chal"}))
	if err != nil {
		t.Fatal(err)
	}
	if u.Host != "auth.tesla.com" || u.Path != "/oauth2/v3/authorize" {
		t.Errorf("login host/path = %s%s", u.Host, u.Path)
	}
	q := u.Query()
	for k, want := range map[string]string{
		"client_id": "client-123", "response_type": "code", "state": "st4te",
		"redirect_uri": "http://localhost:8787/callback", "code_challenge": "chal", "code_challenge_method": "S256",
	} {
		if q.Get(k) != want {
			t.Errorf("%s = %q, want %q", k, q.Get(k), want)
		}
	}
	for _, s := range []string{"offline_access", "vehicle_device_data", "vehicle_location", "vehicle_cmds", "vehicle_charging_cmds"} {
		if !strings.Contains(" "+q.Get("scope")+" ", " "+s+" ") {
			t.Errorf("scope is missing %s: %q", s, q.Get("scope"))
		}
	}
}

func TestDefaultTokenHostIsFleetAuth(t *testing.T) {
	// Tesla moved third-party token calls to fleet-auth in 2025.
	if got := (OAuth{}).tokenURL(); got != "https://fleet-auth.prd.vn.cloud.tesla.com/oauth2/v3/token" {
		t.Fatalf("token URL = %q", got)
	}
}

func tokenServer(t *testing.T, handle func(form url.Values) (int, string)) *httptest.Server {
	t.Helper()
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost {
			t.Errorf("token call used %s", r.Method)
		}
		if err := r.ParseForm(); err != nil {
			t.Error(err)
		}
		code, body := handle(r.PostForm)
		w.WriteHeader(code)
		_, _ = w.Write([]byte(body))
	}))
	t.Cleanup(srv.Close)
	return srv
}

func TestExchangeSendsCodeVerifierAndAudience(t *testing.T) {
	srv := tokenServer(t, func(f url.Values) (int, string) {
		for k, want := range map[string]string{
			"grant_type": "authorization_code", "client_id": "client-123", "client_secret": "s3cret",
			"code": "the-code", "code_verifier": "ver", "audience": "https://fleet-api.prd.na.vn.cloud.tesla.com",
			"redirect_uri": "http://localhost:8787/callback",
		} {
			if f.Get(k) != want {
				t.Errorf("%s = %q, want %q", k, f.Get(k), want)
			}
		}
		return 200, `{"access_token":"at","refresh_token":"rt","expires_in":28800}`
	})
	tok, err := OAuth{TokenURL: srv.URL}.Exchange(context.Background(), testConfig, "s3cret", "the-code", PKCE{Verifier: "ver"})
	if err != nil {
		t.Fatal(err)
	}
	if tok.AccessToken != "at" || tok.RefreshToken != "rt" {
		t.Fatalf("token = %+v", tok)
	}
	if d := time.Until(tok.ExpiresAt); d < 7*time.Hour || d > 9*time.Hour {
		t.Fatalf("expiry %v from now, want ~8h", d)
	}
}

func TestTokenErrorsCarryTeslasReason(t *testing.T) {
	srv := tokenServer(t, func(url.Values) (int, string) {
		return 401, `{"error":"invalid_grant","error_description":"refresh token expired"}`
	})
	_, err := OAuth{TokenURL: srv.URL}.Refresh(context.Background(), testConfig, "old")
	if err == nil || !strings.Contains(err.Error(), "refresh token expired") {
		t.Fatalf("err = %v", err)
	}
}

func TestTokenStoreUsesFreshTokenWithoutRefreshing(t *testing.T) {
	var calls atomic.Int32
	srv := tokenServer(t, func(url.Values) (int, string) { calls.Add(1); return 500, "" })
	path := filepath.Join(t.TempDir(), "tokens.json")
	if err := SaveToken(path, Token{AccessToken: "fresh", RefreshToken: "rt", ExpiresAt: time.Now().Add(time.Hour)}); err != nil {
		t.Fatal(err)
	}
	s := &TokenStore{OAuth: OAuth{TokenURL: srv.URL}, Config: testConfig, Path: path}
	got, err := s.AccessToken(context.Background())
	if err != nil || got != "fresh" || calls.Load() != 0 {
		t.Fatalf("got %q, %v, %d refresh calls", got, err, calls.Load())
	}
}

func TestTokenStoreRefreshesNearExpiryAndSavesRotatedToken(t *testing.T) {
	srv := tokenServer(t, func(f url.Values) (int, string) {
		if f.Get("grant_type") != "refresh_token" || f.Get("refresh_token") != "rt-1" || f.Get("client_id") != "client-123" {
			t.Errorf("refresh form = %v", f)
		}
		if f.Get("client_secret") != "" {
			t.Error("refresh sent a client secret; Tesla does not need one and the server never has it")
		}
		return 200, `{"access_token":"at-2","refresh_token":"rt-2","expires_in":28800}`
	})
	path := filepath.Join(t.TempDir(), "tokens.json")
	if err := SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now().Add(2 * time.Minute)}); err != nil {
		t.Fatal(err)
	}
	s := &TokenStore{OAuth: OAuth{TokenURL: srv.URL}, Config: testConfig, Path: path}
	got, err := s.AccessToken(context.Background())
	if err != nil || got != "at-2" {
		t.Fatalf("got %q, %v", got, err)
	}
	saved, err := LoadToken(path)
	if err != nil || saved.RefreshToken != "rt-2" {
		t.Fatalf("rotated refresh token not saved: %+v %v", saved, err)
	}
	assertMode(t, path, 0o600)
}

func TestTokenStoreNotLoggedIn(t *testing.T) {
	s := &TokenStore{Config: testConfig, Path: filepath.Join(t.TempDir(), "none.json")}
	if _, err := s.AccessToken(context.Background()); !errors.Is(err, ErrNotLoggedIn) {
		t.Fatalf("err = %v, want ErrNotLoggedIn", err)
	}
}

func TestTokenStoreKeepsRefreshedTokenWhenSaveFails(t *testing.T) {
	var refreshes atomic.Int32
	srv := tokenServer(t, func(url.Values) (int, string) {
		refreshes.Add(1)
		return 200, `{"access_token":"at-2","refresh_token":"rt-2","expires_in":28800}`
	})
	path := filepath.Join(t.TempDir(), "tokens.json")
	if err := SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now().Add(time.Minute)}); err != nil {
		t.Fatal(err)
	}
	var warned []string
	s := &TokenStore{
		OAuth: OAuth{TokenURL: srv.URL}, Config: testConfig, Path: path,
		Warn: func(m string) { warned = append(warned, m) },
		save: func(string, Token) error { return errors.New("disk full") },
	}

	// Tesla has already retired rt-1, so losing at-2/rt-2 would end the login.
	for i := 0; i < 2; i++ {
		got, err := s.AccessToken(context.Background())
		if err != nil || got != "at-2" {
			t.Fatalf("call %d: got %q, %v", i, got, err)
		}
	}
	if n := refreshes.Load(); n != 1 {
		t.Fatalf("refreshed %d times; the in-memory token should have been reused", n)
	}
	if len(warned) != 1 || !strings.Contains(warned[0], "disk full") {
		t.Fatalf("warnings = %v", warned)
	}
}

func TestTwoProcessesSpendTheRefreshTokenOnce(t *testing.T) {
	var refreshes atomic.Int32
	srv := tokenServer(t, func(f url.Values) (int, string) {
		refreshes.Add(1)
		time.Sleep(50 * time.Millisecond) // widen the race window
		return 200, `{"access_token":"at-2","refresh_token":"rt-2","expires_in":28800}`
	})
	path := filepath.Join(t.TempDir(), "tokens.json")
	if err := SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now().Add(time.Minute)}); err != nil {
		t.Fatal(err)
	}
	// Two stores stand in for the MCP server and a teslactl run: separate
	// mutexes, shared file.
	var wg sync.WaitGroup
	got := make([]string, 2)
	for i := range got {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			s := &TokenStore{OAuth: OAuth{TokenURL: srv.URL}, Config: testConfig, Path: path}
			tok, err := s.AccessToken(context.Background())
			if err != nil {
				t.Error(err)
			}
			got[i] = tok
		}(i)
	}
	wg.Wait()
	if n := refreshes.Load(); n != 1 {
		t.Fatalf("the single-use refresh token was spent %d times", n)
	}
	if got[0] != "at-2" || got[1] != "at-2" {
		t.Fatalf("tokens = %v", got)
	}
}

func TestTokenStoreReadsConfigOnEveryRefresh(t *testing.T) {
	srv := tokenServer(t, func(f url.Values) (int, string) {
		if f.Get("client_id") != "updated-client" {
			t.Errorf("refresh used client_id %q, want the config as it is now", f.Get("client_id"))
		}
		return 200, `{"access_token":"at-2","refresh_token":"rt-2","expires_in":28800}`
	})
	path := filepath.Join(t.TempDir(), "tokens.json")
	_ = SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now()})
	cfg := testConfig
	s := &TokenStore{OAuth: OAuth{TokenURL: srv.URL}, Path: path, LoadConfig: func() (Config, error) { return cfg, nil }}
	cfg.ClientID = "updated-client"
	if _, err := s.AccessToken(context.Background()); err != nil {
		t.Fatal(err)
	}
}

func TestUnsavedTokenIsSavedOnALaterCall(t *testing.T) {
	var refreshes atomic.Int32
	srv := tokenServer(t, func(url.Values) (int, string) {
		refreshes.Add(1)
		return 200, `{"access_token":"at-2","refresh_token":"rt-2","expires_in":28800}`
	})
	path := filepath.Join(t.TempDir(), "tokens.json")
	_ = SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now()})
	failing := true
	s := &TokenStore{
		OAuth: OAuth{TokenURL: srv.URL}, Config: testConfig, Path: path, Warn: func(string) {},
		save: func(p string, tok Token) error {
			if failing {
				return errors.New("disk full")
			}
			return SaveToken(p, tok)
		},
	}
	if _, err := s.AccessToken(context.Background()); err != nil {
		t.Fatal(err)
	}
	failing = false // the disk has room again
	if _, err := s.AccessToken(context.Background()); err != nil {
		t.Fatal(err)
	}
	saved, err := LoadToken(path)
	if err != nil || saved.RefreshToken != "rt-2" {
		t.Fatalf("the retried save did not land: %+v %v", saved, err)
	}
	if refreshes.Load() != 1 {
		t.Fatalf("refreshed %d times", refreshes.Load())
	}
}

func TestUnsavedFallbackFileSurvivesARestart(t *testing.T) {
	srv := tokenServer(t, func(url.Values) (int, string) {
		return 200, `{"access_token":"at-2","refresh_token":"rt-2","expires_in":28800}`
	})
	path := filepath.Join(t.TempDir(), "tokens.json")
	_ = SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now()})
	s := &TokenStore{
		OAuth: OAuth{TokenURL: srv.URL}, Config: testConfig, Path: path, Warn: func(string) {},
		save: func(p string, tok Token) error {
			if p == path {
				return errors.New("cannot replace tokens.json")
			}
			return SaveToken(p, tok)
		},
	}
	if _, err := s.AccessToken(context.Background()); err != nil {
		t.Fatal(err)
	}
	// A new process, with no memory of the refresh, must find rt-2 on disk.
	restarted := &TokenStore{Config: testConfig, Path: path, OAuth: OAuth{TokenURL: "http://unused.invalid"}}
	got, err := restarted.AccessToken(context.Background())
	if err != nil || got != "at-2" {
		t.Fatalf("after restart: %q, %v", got, err)
	}
}

func TestStaleMemoryNeverOverwritesANewerLogin(t *testing.T) {
	path := filepath.Join(t.TempDir(), "tokens.json")
	newer := Token{AccessToken: "at-3", RefreshToken: "rt-3", ExpiresAt: time.Now().Add(9 * time.Hour)}
	_ = SaveToken(path, newer)
	s := &TokenStore{Config: testConfig, Path: path, mem: &Token{AccessToken: "at-2", RefreshToken: "rt-2", ExpiresAt: time.Now().Add(time.Hour)}}
	got, err := s.AccessToken(context.Background())
	if err != nil || got != "at-3" {
		t.Fatalf("got %q, %v", got, err)
	}
	if saved, _ := LoadToken(path); saved.RefreshToken != "rt-3" {
		t.Fatalf("an older in-memory token overwrote the newer login: %+v", saved)
	}
}

func TestRetriedSaveWaitsForTheTokenLock(t *testing.T) {
	path := filepath.Join(t.TempDir(), "tokens.json")
	_ = SaveToken(path, Token{AccessToken: "at-1", RefreshToken: "rt-1", ExpiresAt: time.Now()})
	s := &TokenStore{
		Config: testConfig, Path: path,
		mem: &Token{AccessToken: "at-2", RefreshToken: "rt-2", ExpiresAt: time.Now().Add(time.Hour)},
	}

	// Another process holds the lock, as during its own refresh.
	unlock, err := lockFile(path + ".lock")
	if err != nil {
		t.Fatal(err)
	}
	done := make(chan struct{})
	go func() { _, _ = s.AccessToken(context.Background()); close(done) }()
	time.Sleep(50 * time.Millisecond)
	if saved, _ := LoadToken(path); saved.RefreshToken != "rt-1" {
		t.Fatal("the retried save wrote tokens.json while another process held the lock")
	}
	unlock()
	<-done
	if saved, _ := LoadToken(path); saved.RefreshToken != "rt-2" {
		t.Fatalf("after the lock was released the save did not land: %+v", saved)
	}
}
