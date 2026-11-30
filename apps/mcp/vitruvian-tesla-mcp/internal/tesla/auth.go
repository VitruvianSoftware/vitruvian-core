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
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"strings"
	"sync"
	"time"
)

// Scopes are the permissions the login asks for: read the car (including its
// location), send commands, and keep a refresh token so the login lasts.
const Scopes = "openid offline_access user_data vehicle_device_data vehicle_location vehicle_cmds vehicle_charging_cmds"

// OAuth talks to Tesla's sign-in service. The zero value uses Tesla's hosts.
type OAuth struct {
	AuthorizeURL string
	TokenURL     string
	HTTP         *http.Client
}

// The hosts Tesla documents for third-party apps: users sign in at
// auth.tesla.com, and apps trade codes for tokens at fleet-auth.
const (
	defaultAuthorizeURL = "https://auth.tesla.com/oauth2/v3/authorize"
	defaultTokenURL     = "https://fleet-auth.prd.vn.cloud.tesla.com/oauth2/v3/token"
)

func (o OAuth) authorizeURL() string {
	if o.AuthorizeURL != "" {
		return o.AuthorizeURL
	}
	return defaultAuthorizeURL
}

func (o OAuth) tokenURL() string {
	if o.TokenURL != "" {
		return o.TokenURL
	}
	return defaultTokenURL
}

func (o OAuth) client() *http.Client {
	if o.HTTP != nil {
		return o.HTTP
	}
	return &http.Client{Timeout: 30 * time.Second}
}

// Token is a saved login.
type Token struct {
	AccessToken  string    `json:"access_token"`
	RefreshToken string    `json:"refresh_token"`
	ExpiresAt    time.Time `json:"expires_at"`
}

// PKCE is a one-time proof that the code exchange comes from the process that
// started the login.
type PKCE struct{ Verifier, Challenge string }

// NewPKCE makes a fresh verifier and its S256 challenge.
func NewPKCE() (PKCE, error) {
	v, err := randomString(32)
	if err != nil {
		return PKCE{}, err
	}
	sum := sha256.Sum256([]byte(v))
	return PKCE{Verifier: v, Challenge: base64.RawURLEncoding.EncodeToString(sum[:])}, nil
}

func randomString(n int) (string, error) {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		return "", err
	}
	return base64.RawURLEncoding.EncodeToString(b), nil
}

// NewState makes the anti-forgery value the callback must echo back.
func NewState() (string, error) { return randomString(16) }

// LoginURL is the page the user opens to sign in and approve the scopes.
func (o OAuth) LoginURL(cfg Config, state string, pkce PKCE) string {
	q := url.Values{
		"response_type":         {"code"},
		"client_id":             {cfg.ClientID},
		"redirect_uri":          {cfg.RedirectURI()},
		"scope":                 {Scopes},
		"state":                 {state},
		"code_challenge":        {pkce.Challenge},
		"code_challenge_method": {"S256"},
		"prompt_missing_scopes": {"true"},
	}
	return o.authorizeURL() + "?" + q.Encode()
}

// Exchange trades the code from the callback for a token.
func (o OAuth) Exchange(ctx context.Context, cfg Config, clientSecret, code string, pkce PKCE) (Token, error) {
	base, err := cfg.Region.FleetBaseURL()
	if err != nil {
		return Token{}, err
	}
	return o.post(ctx, url.Values{
		"grant_type":    {"authorization_code"},
		"client_id":     {cfg.ClientID},
		"client_secret": {clientSecret},
		"code":          {code},
		"redirect_uri":  {cfg.RedirectURI()},
		"code_verifier": {pkce.Verifier},
		"audience":      {base},
	}, "")
}

// Refresh trades a refresh token for a new token. Tesla rotates refresh
// tokens, so the caller must save what comes back.
func (o OAuth) Refresh(ctx context.Context, cfg Config, refreshToken string) (Token, error) {
	return o.post(ctx, url.Values{
		"grant_type":    {"refresh_token"},
		"client_id":     {cfg.ClientID},
		"refresh_token": {refreshToken},
	}, refreshToken)
}

// PartnerToken is the app's own token, used once to register the domain.
func (o OAuth) PartnerToken(ctx context.Context, cfg Config, clientSecret string) (string, error) {
	base, err := cfg.Region.FleetBaseURL()
	if err != nil {
		return "", err
	}
	t, err := o.post(ctx, url.Values{
		"grant_type":    {"client_credentials"},
		"client_id":     {cfg.ClientID},
		"client_secret": {clientSecret},
		"scope":         {"openid vehicle_device_data vehicle_cmds vehicle_charging_cmds"},
		"audience":      {base},
	}, "")
	return t.AccessToken, err
}

type tokenResponse struct {
	AccessToken      string `json:"access_token"`
	RefreshToken     string `json:"refresh_token"`
	ExpiresIn        int64  `json:"expires_in"`
	Error            string `json:"error"`
	ErrorDescription string `json:"error_description"`
}

func (o OAuth) post(ctx context.Context, form url.Values, oldRefresh string) (Token, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, o.tokenURL(), strings.NewReader(form.Encode()))
	if err != nil {
		return Token{}, err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	resp, err := o.client().Do(req)
	if err != nil {
		return Token{}, fmt.Errorf("reaching Tesla sign-in: %w", err)
	}
	defer func() { _ = resp.Body.Close() }()
	body, err := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if err != nil {
		return Token{}, err
	}
	var tr tokenResponse
	_ = json.Unmarshal(body, &tr)
	if resp.StatusCode != http.StatusOK || tr.AccessToken == "" {
		msg := tr.ErrorDescription
		if msg == "" {
			msg = tr.Error
		}
		if msg == "" {
			msg = strings.TrimSpace(string(body))
		}
		return Token{}, fmt.Errorf("tesla sign-in refused (%s): %s", resp.Status, msg)
	}
	t := Token{AccessToken: tr.AccessToken, RefreshToken: tr.RefreshToken}
	if t.RefreshToken == "" {
		t.RefreshToken = oldRefresh
	}
	expiresIn := tr.ExpiresIn
	if expiresIn <= 0 {
		expiresIn = 3600
	}
	t.ExpiresAt = time.Now().Add(time.Duration(expiresIn) * time.Second)
	return t, nil
}

// ErrNotLoggedIn means there is no saved login.
var ErrNotLoggedIn = errors.New("not logged in to Tesla: run `teslactl login`")

// TokenStore hands out a valid access token, refreshing and saving it when it
// is about to expire. It is safe for concurrent use, and across processes: a
// file lock stops the MCP server and a teslactl run from both spending the
// same single-use refresh token.
type TokenStore struct {
	OAuth OAuth
	// Config is used when LoadConfig is nil.
	Config Config
	// LoadConfig, when set, is called on every refresh so a long-running
	// server picks up a later `teslactl setup`.
	LoadConfig func() (Config, error)
	Path       string
	Now        func() time.Time
	// Warn reports a problem that did not stop the call, such as a refreshed
	// token that could not be saved. Defaults to stderr.
	Warn func(string)

	// save writes the token; tests replace it to simulate a failing disk.
	save func(string, Token) error

	mu sync.Mutex
	// mem holds a refreshed token that could not be saved, so it is not lost:
	// Tesla has already retired the refresh token it replaced.
	mem *Token
}

func (s *TokenStore) config() (Config, error) {
	if s.LoadConfig != nil {
		return s.LoadConfig()
	}
	return s.Config, nil
}

func (s *TokenStore) warn(msg string) {
	if s.Warn != nil {
		s.Warn(msg)
		return
	}
	fmt.Fprintln(os.Stderr, "teslactl:", msg)
}

// refreshMargin refreshes a token this long before it expires, so a request
// never goes out with a token that dies in flight.
const refreshMargin = 5 * time.Minute

// LoadToken reads the saved login.
func LoadToken(path string) (Token, error) {
	var t Token
	data, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return t, ErrNotLoggedIn
	}
	if err != nil {
		return t, err
	}
	if err := json.Unmarshal(data, &t); err != nil {
		return t, fmt.Errorf("reading %s: %w", path, err)
	}
	if t.AccessToken == "" {
		return t, ErrNotLoggedIn
	}
	return t, nil
}

// SaveToken writes the login, readable only by the user.
func SaveToken(path string, t Token) error {
	data, err := json.MarshalIndent(t, "", "  ")
	if err != nil {
		return err
	}
	return WritePrivate(path, append(data, '\n'))
}

// AccessToken returns a token good for at least refreshMargin.
func (s *TokenStore) AccessToken(ctx context.Context) (string, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	now := time.Now
	if s.Now != nil {
		now = s.Now
	}
	fresh := func(t Token) bool { return now().Add(refreshMargin).Before(t.ExpiresAt) }

	if s.mem != nil {
		s.persistMem()
	}
	if s.mem != nil && fresh(*s.mem) {
		return s.mem.AccessToken, nil
	}
	t, err := s.current()
	if err != nil {
		return "", err
	}
	if fresh(t) {
		return t.AccessToken, nil
	}

	// Refresh under a file lock, and re-read once it is held: another process
	// may have refreshed while this one waited, and the old refresh token is
	// then dead.
	unlock, err := lockFile(s.Path + ".lock")
	if err != nil {
		return "", fmt.Errorf("locking the Tesla login: %w", err)
	}
	defer unlock()
	if t, err = s.current(); err != nil {
		return "", err
	}
	if fresh(t) {
		return t.AccessToken, nil
	}
	if t.RefreshToken == "" {
		return "", fmt.Errorf("the Tesla login expired and has no refresh token: run `teslactl login`")
	}
	cfg, err := s.config()
	if err != nil {
		return "", err
	}
	nt, err := s.OAuth.Refresh(ctx, cfg, t.RefreshToken)
	if err != nil {
		return "", fmt.Errorf("refreshing the Tesla login (run `teslactl login` if this keeps failing): %w", err)
	}
	save := SaveToken
	if s.save != nil {
		save = s.save
	}
	if err := save(s.Path, nt); err != nil {
		// Keep going on the new token: it is the only valid one now. Try the
		// fallback file at once, and the real file again on every later call.
		s.mem = &nt
		if ferr := save(s.unsavedPath(), nt); ferr == nil {
			s.warn("could not save the refreshed Tesla login to " + s.Path + " (" + err.Error() + "); saved it to " + s.unsavedPath() + " and will move it back on the next call")
		} else {
			s.warn("could not save the refreshed Tesla login (" + err.Error() + "); holding it in memory and retrying on every call. If this process exits first, run `teslactl login`.")
		}
		return nt.AccessToken, nil
	}
	_ = os.Remove(s.unsavedPath())
	s.mem = nil
	return nt.AccessToken, nil
}

// current is the newest token: the saved one, or one held in memory because
// it could not be saved.
func (s *TokenStore) current() (Token, error) {
	t, err := LoadToken(s.Path)
	// A token another process could not save to the main file.
	if u, uerr := LoadToken(s.unsavedPath()); uerr == nil && (err != nil || u.ExpiresAt.After(t.ExpiresAt)) {
		t, err = u, nil
	}
	if s.mem != nil && (err != nil || s.mem.ExpiresAt.After(t.ExpiresAt)) {
		return *s.mem, nil
	}
	return t, err
}

// unsavedPath is where a refreshed token goes when the main file cannot be
// written, so it outlives this process.
func (s *TokenStore) unsavedPath() string { return s.Path + ".unsaved" }

// persistMem retries saving a token that is only in memory, and drops the
// fallback file once the main file holds it.
func (s *TokenStore) persistMem() {
	// Same lock as a refresh, so this never races another process's save.
	unlock, err := lockFile(s.Path + ".lock")
	if err != nil {
		return
	}
	defer unlock()
	// Never overwrite a newer login another process saved meanwhile.
	if t, err := LoadToken(s.Path); err == nil && !s.mem.ExpiresAt.After(t.ExpiresAt) {
		s.mem = nil
		_ = os.Remove(s.unsavedPath())
		return
	}
	save := SaveToken
	if s.save != nil {
		save = s.save
	}
	if err := save(s.Path, *s.mem); err == nil {
		s.mem = nil
		_ = os.Remove(s.unsavedPath())
	}
}
