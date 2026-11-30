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
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestConfigValidate(t *testing.T) {
	good := Config{ClientID: "abc", Region: RegionNA, Domain: "example.com"}
	if err := good.Validate(); err != nil {
		t.Fatalf("valid config rejected: %v", err)
	}
	for name, c := range map[string]Config{
		"no client id":   {Region: RegionNA, Domain: "example.com"},
		"bad region":     {ClientID: "a", Region: "us", Domain: "example.com"},
		"scheme":         {ClientID: "a", Domain: "https://example.com"},
		"path":           {ClientID: "a", Domain: "example.com/keys"},
		"uppercase":      {ClientID: "a", Domain: "Example.com"},
		"no dot":         {ClientID: "a", Domain: "localhost"},
		"missing domain": {ClientID: "a"},
		"port in domain": {ClientID: "a", Domain: "example.com:8443"},
	} {
		if err := c.Validate(); err == nil {
			t.Errorf("%s: accepted %+v", name, c)
		}
	}
}

func TestConfigURLs(t *testing.T) {
	c := Config{Domain: "cars.example.com"}
	if got, want := c.RedirectURI(), "http://localhost:8787/callback"; got != want {
		t.Errorf("RedirectURI = %q, want %q", got, want)
	}
	c.RedirectPort = 9000
	if got := c.RedirectURI(); got != "http://localhost:9000/callback" {
		t.Errorf("RedirectURI with port = %q", got)
	}
	if got, want := c.PublicKeyURL(), "https://cars.example.com/.well-known/appspecific/com.tesla.3p.public-key.pem"; got != want {
		t.Errorf("PublicKeyURL = %q, want %q", got, want)
	}
	if got, want := c.PairingURL(), "https://tesla.com/_ak/cars.example.com"; got != want {
		t.Errorf("PairingURL = %q, want %q", got, want)
	}
}

func TestRegionHosts(t *testing.T) {
	for r, want := range map[Region]string{
		"":       "https://fleet-api.prd.na.vn.cloud.tesla.com",
		RegionNA: "https://fleet-api.prd.na.vn.cloud.tesla.com",
		RegionEU: "https://fleet-api.prd.eu.vn.cloud.tesla.com",
		RegionCN: "https://fleet-api.prd.cn.vn.cloud.tesla.cn",
	} {
		got, err := r.FleetBaseURL()
		if err != nil || got != want {
			t.Errorf("%q: got %q, %v; want %q", r, got, err, want)
		}
	}
}

func TestDefaultPaths(t *testing.T) {
	t.Setenv("TESLA_MCP_HOME", "/tmp/explicit")
	p, err := DefaultPaths()
	if err != nil || p.Dir != "/tmp/explicit" {
		t.Fatalf("TESLA_MCP_HOME ignored: %+v %v", p, err)
	}
	t.Setenv("TESLA_MCP_HOME", "")
	t.Setenv("XDG_CONFIG_HOME", "/tmp/xdg")
	p, _ = DefaultPaths()
	if p.Dir != filepath.Join("/tmp/xdg", "vitruvian", "tesla-mcp") {
		t.Fatalf("XDG_CONFIG_HOME ignored: %q", p.Dir)
	}
}

func TestSaveLoadConfigIsPrivate(t *testing.T) {
	p := Paths{Dir: filepath.Join(t.TempDir(), "nested", "tesla")}
	if _, err := LoadConfig(p); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing config: want ErrNotExist, got %v", err)
	}
	want := Config{ClientID: "id", Region: RegionEU, Domain: "example.com", VIN: "5YJ3E1EA7KF000001", RedirectPort: 9001}
	if err := SaveConfig(p, want); err != nil {
		t.Fatal(err)
	}
	got, err := LoadConfig(p)
	if err != nil || got != want {
		t.Fatalf("round trip: got %+v, %v", got, err)
	}
	assertMode(t, p.Dir, 0o700)
	assertMode(t, p.Config(), 0o600)
}

func TestWritePrivateLeavesAnExistingDirectoryAlone(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "shared")
	if err := os.Mkdir(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := WritePrivate(filepath.Join(dir, "f"), []byte("x")); err != nil {
		t.Fatal(err)
	}
	assertMode(t, dir, 0o755)
	assertMode(t, filepath.Join(dir, "f"), 0o600)
}

func TestWritePrivateReplacesAtomically(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "f")
	if err := WritePrivate(path, []byte("one")); err != nil {
		t.Fatal(err)
	}
	if err := WritePrivate(path, []byte("two")); err != nil {
		t.Fatal(err)
	}
	data, _ := os.ReadFile(path)
	if string(data) != "two" {
		t.Fatalf("got %q", data)
	}
	entries, _ := os.ReadDir(dir)
	for _, e := range entries {
		if strings.HasPrefix(e.Name(), ".tmp-") {
			t.Fatalf("left a temp file behind: %s", e.Name())
		}
	}
}

func assertMode(t *testing.T, path string, want os.FileMode) {
	t.Helper()
	fi, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if got := fi.Mode().Perm(); got != want {
		t.Errorf("%s mode = %o, want %o", path, got, want)
	}
}

func TestValidateVIN(t *testing.T) {
	for _, v := range []string{"5YJ3E1EA7KF000001", "7SAYGDEE0NF123456"} {
		if err := ValidateVIN(v); err != nil {
			t.Errorf("%s rejected: %v", v, err)
		}
	}
	for _, v := range []string{"", "5YJ", "5YJ3E1EA7KF0000011", "5yj3e1ea7kf000001", "5YJ3E1EA7KF00000I", "5YJ3E1EA7KF00000Q", "5YJ3E1EA7KF/00001"} {
		if err := ValidateVIN(v); err == nil {
			t.Errorf("%q accepted", v)
		}
	}
	bad := Config{ClientID: "a", Domain: "example.com", VIN: "nope"}
	if err := bad.Validate(); err == nil {
		t.Error("config with a malformed VIN accepted")
	}
}
