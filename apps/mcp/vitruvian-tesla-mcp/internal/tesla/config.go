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

// Package tesla is the Tesla Fleet API client, signed-command layer and MCP
// server behind teslactl.
package tesla

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

// Region is a Tesla Fleet API region. Each one has its own API host.
type Region string

// The regions Tesla runs the Fleet API in.
const (
	RegionNA Region = "na"
	RegionEU Region = "eu"
	RegionCN Region = "cn"
)

// FleetBaseURL is the Fleet API host for the region.
func (r Region) FleetBaseURL() (string, error) {
	switch r {
	case RegionNA, "":
		return "https://fleet-api.prd.na.vn.cloud.tesla.com", nil
	case RegionEU:
		return "https://fleet-api.prd.eu.vn.cloud.tesla.com", nil
	case RegionCN:
		return "https://fleet-api.prd.cn.vn.cloud.tesla.cn", nil
	}
	return "", fmt.Errorf("unknown region %q: use na, eu or cn", r)
}

// Config is what `teslactl setup` records. None of it is secret.
type Config struct {
	// ClientID is the app's client id from developer.tesla.com.
	ClientID string `json:"client_id"`
	// Region picks the Fleet API host: na (North America and Asia-Pacific),
	// eu (Europe, Middle East, Africa) or cn (China).
	Region Region `json:"region"`
	// Domain hosts the public key at /.well-known/appspecific/com.tesla.3p.public-key.pem.
	// It is the name the car shows for the key in its Locks screen.
	Domain string `json:"domain"`
	// VIN is the car the tools act on when a call names none.
	VIN string `json:"vin,omitempty"`
	// RedirectPort is the localhost port the login callback listens on. It must
	// match a redirect URI registered on the app: http://localhost:<port>/callback.
	RedirectPort int `json:"redirect_port,omitempty"`
}

// DefaultRedirectPort is the login callback port when the config names none.
const DefaultRedirectPort = 8787

// RedirectURI is the OAuth callback the app must have registered.
func (c Config) RedirectURI() string {
	port := c.RedirectPort
	if port == 0 {
		port = DefaultRedirectPort
	}
	return fmt.Sprintf("http://localhost:%d/callback", port)
}

// Validate reports the first missing or malformed field.
func (c Config) Validate() error {
	if strings.TrimSpace(c.ClientID) == "" {
		return errors.New("client_id is not set: run `teslactl setup --client-id ...`")
	}
	if _, err := c.Region.FleetBaseURL(); err != nil {
		return err
	}
	if err := ValidateDomain(c.Domain); err != nil {
		return err
	}
	if c.VIN != "" {
		if err := ValidateVIN(c.VIN); err != nil {
			return err
		}
	}
	return nil
}

// ValidateDomain checks a bare host name: no scheme, path or port.
func ValidateDomain(d string) error {
	if d == "" {
		return errors.New("domain is not set: run `teslactl setup --domain ...`")
	}
	if strings.ContainsAny(d, "/:@ ") || !strings.Contains(d, ".") || d != strings.ToLower(d) {
		return fmt.Errorf("domain %q must be a lowercase host name such as example.com, with no scheme or path", d)
	}
	return nil
}

// ValidateVIN checks the shape of a vehicle identification number: 17
// letters and digits, never I, O or Q.
func ValidateVIN(v string) error {
	if len(v) != 17 {
		return fmt.Errorf("%q is not a VIN: a VIN has 17 characters", v)
	}
	for _, r := range v {
		ok := (r >= '0' && r <= '9') || (r >= 'A' && r <= 'Z' && r != 'I' && r != 'O' && r != 'Q')
		if !ok {
			return fmt.Errorf("%q is not a VIN: only digits and capital letters other than I, O and Q", v)
		}
	}
	return nil
}

// PublicKeyURL is where Tesla and the car fetch the public key from.
func (c Config) PublicKeyURL() string {
	return "https://" + c.Domain + "/.well-known/appspecific/com.tesla.3p.public-key.pem"
}

// PairingURL is the link that, opened on a phone with the Tesla app, adds the
// key to the car.
func (c Config) PairingURL() string {
	return "https://tesla.com/_ak/" + c.Domain
}

// Paths are the files teslactl keeps, all inside one private directory.
type Paths struct{ Dir string }

// DefaultPaths honours TESLA_MCP_HOME, then XDG_CONFIG_HOME, then ~/.config.
func DefaultPaths() (Paths, error) {
	if d := os.Getenv("TESLA_MCP_HOME"); d != "" {
		return Paths{Dir: d}, nil
	}
	base := os.Getenv("XDG_CONFIG_HOME")
	if base == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return Paths{}, fmt.Errorf("finding the home directory: %w", err)
		}
		base = filepath.Join(home, ".config")
	}
	return Paths{Dir: filepath.Join(base, "vitruvian", "tesla-mcp")}, nil
}

// Config is the settings file.
func (p Paths) Config() string { return filepath.Join(p.Dir, "config.json") }

// Tokens holds the OAuth access and refresh tokens.
func (p Paths) Tokens() string { return filepath.Join(p.Dir, "tokens.json") }

// PrivateKey is the key that signs commands. It never leaves this machine.
func (p Paths) PrivateKey() string { return filepath.Join(p.Dir, "private-key.pem") }

// PublicKey is the half that gets hosted on the domain.
func (p Paths) PublicKey() string { return filepath.Join(p.Dir, "public-key.pem") }

// Sessions caches signed-session state so a command skips the handshake.
func (p Paths) Sessions() string { return filepath.Join(p.Dir, "sessions.json") }

// Audit is the append-only log of every command sent to the car.
func (p Paths) Audit() string { return filepath.Join(p.Dir, "audit.log") }

// Wakes is the wake budget shared by every teslactl process.
func (p Paths) Wakes() string { return filepath.Join(p.Dir, "wakes.json") }

// LoadConfig reads the settings file. A missing file is os.ErrNotExist.
func LoadConfig(p Paths) (Config, error) {
	var c Config
	data, err := os.ReadFile(p.Config())
	if err != nil {
		return c, err
	}
	if err := json.Unmarshal(data, &c); err != nil {
		return c, fmt.Errorf("reading %s: %w", p.Config(), err)
	}
	return c, nil
}

// SaveConfig writes the settings file.
func SaveConfig(p Paths, c Config) error {
	data, err := json.MarshalIndent(c, "", "  ")
	if err != nil {
		return err
	}
	return WritePrivate(p.Config(), append(data, '\n'))
}

// WritePrivate writes a file only the user can read, creating its directory
// (also user-only) if it is missing. A directory that already exists keeps
// its mode: it may be one the user chose and shares (TESLA_MCP_HOME). It
// writes a temporary file and renames it so a crash never leaves half a token
// file behind.
func WritePrivate(path string, data []byte) error {
	dir := filepath.Dir(path)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	tmp, err := os.CreateTemp(dir, ".tmp-*")
	if err != nil {
		return err
	}
	defer func() { _ = os.Remove(tmp.Name()) }()
	if err := tmp.Chmod(0o600); err != nil {
		_ = tmp.Close()
		return err
	}
	if _, err := tmp.Write(data); err != nil {
		_ = tmp.Close()
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	return os.Rename(tmp.Name(), path)
}
