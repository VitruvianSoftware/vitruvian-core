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

package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	vitruviantesla "github.com/VitruvianSoftware/vitruvian-tesla-mcp"
	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/agents"
	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla"
)

// The built-in plugin must carry everything install writes, dotfiles included.
func TestEmbeddedPluginHasEveryFile(t *testing.T) {
	p := vitruviantesla.Plugin()
	for _, name := range []string{
		"plugin.json",
		".claude-plugin/plugin.json",
		".codex-plugin/plugin.json",
		"icon.svg",
		"skills/tesla-setup/SKILL.md",
		"skills/tesla-control/SKILL.md",
		"sidecars/panel/sidecar.json",
		"sidecars/panel/package.json",
		"sidecars/panel/main.mjs",
		"sidecars/panel/lib/tesla_client.mjs",
		"sidecars/panel/index.html",
		"sidecars/panel/app.js",
		"sidecars/panel/styles.css",
	} {
		data, err := fs.ReadFile(p, name)
		if err != nil {
			t.Errorf("%s: %v", name, err)
			continue
		}
		if name == "plugin.json" || name == ".claude-plugin/plugin.json" || name == ".codex-plugin/plugin.json" {
			var m struct {
				Name    string `json:"name"`
				Version string `json:"version"`
			}
			if err := json.Unmarshal(data, &m); err != nil {
				t.Errorf("%s: %v", name, err)
			}
			if m.Name != agents.Name || m.Version != tesla.Version {
				t.Errorf("%s: name %q version %q, want %q %q", name, m.Name, m.Version, agents.Name, tesla.Version)
			}
		} else if strings.HasSuffix(name, ".json") {
			var anyObj map[string]any
			if err := json.Unmarshal(data, &anyObj); err != nil {
				t.Errorf("%s: %v", name, err)
			}
		}
	}
}

func TestInstallCommand(t *testing.T) {
	dir := t.TempDir()
	exe := filepath.Join(dir, "teslactl")
	if err := os.WriteFile(exe, []byte("#!/bin/sh\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	plain := filepath.Join(dir, "notes.txt")
	if err := os.WriteFile(plain, nil, 0o644); err != nil {
		t.Fatal(err)
	}
	running := func(p string) func() (string, error) { return func() (string, error) { return p, nil } }

	if got, err := installCommand(exe, nil); err != nil || got != exe {
		t.Errorf("explicit path: %q, %v", got, err)
	}
	for _, bad := range []string{plain, dir, filepath.Join(dir, "missing")} {
		if _, err := installCommand(bad, nil); err == nil {
			t.Errorf("%s: want an error", bad)
		}
	}
	// The running binary lives in a temporary folder here, so it is refused.
	if _, err := installCommand("", running(exe)); err == nil || !strings.Contains(err.Error(), "--command") {
		t.Errorf("temporary binary: %v", err)
	}
	if _, err := installCommand("", func() (string, error) { return "", errors.New("no") }); err == nil {
		t.Error("want an error when the running binary cannot be found")
	}
}

func TestLooksTemporary(t *testing.T) {
	for p, want := range map[string]bool{
		"/Users/me/.local/bin/teslactl": false,
		"/opt/homebrew/bin/teslactl":    false,
		"/private/var/tmp/_bazel_me/abc/execroot/_main/bazel-out/darwin_arm64-fastbuild/bin/teslactl": true,
		"/repo/bazel-out/k8-fastbuild/bin/teslactl_/teslactl":                                         true,
		"/Users/me/Library/Caches/go-build/ab/teslactl":                                               true,
		filepath.Join(os.TempDir(), "go-run-1", "exe", "teslactl"):                                    true,
		"/var/folders/x/T/go-build2251/b001/exe/teslactl":                                             true,
		"/tmp/teslactl":                     true,
		"/private/tmp/bin/teslactl":         true,
		"/Users/me/src/go-builder/teslactl": false,
		"/Users/me/bazel-outlet/teslactl":   false,
		"/Users/me/tmp/teslactl":            false,
	} {
		if got := looksTemporary(p); got != want {
			t.Errorf("looksTemporary(%q) = %v, want %v", p, got, want)
		}
	}
}

func TestReport(t *testing.T) {
	var out bytes.Buffer
	err := report(&out, []agents.Result{
		{Agent: agents.ClaudeCode, Outcome: agents.Installed, Detail: "ok"},
		{Agent: agents.OpenCode, Outcome: agents.Failed, Detail: "boom"},
	}, false)
	if err == nil || !strings.Contains(err.Error(), "1 of 2") {
		t.Errorf("err = %v", err)
	}
	for _, want := range []string{"Claude Code", "installed", "OpenCode", "boom", "Restart", "teslactl doctor"} {
		if !strings.Contains(out.String(), want) {
			t.Errorf("output lacks %q:\n%s", want, out.String())
		}
	}

	out.Reset()
	if err := report(&out, []agents.Result{{Agent: agents.Antigravity, Outcome: agents.Skipped, Detail: "not here"}}, true); err != nil {
		t.Error(err)
	}
	if strings.Contains(out.String(), "Restart") {
		t.Errorf("nothing changed but asked for a restart:\n%s", out.String())
	}
}

func TestXDGConfigHomeIgnoresRelativeValues(t *testing.T) {
	for v, want := range map[string]string{"": "", "rel/xdg": "", "./x": "", "/abs/xdg": "/abs/xdg"} {
		got := xdgConfigHome(func(string) string { return v })
		if got != want {
			t.Errorf("XDG_CONFIG_HOME=%q: got %q, want %q", v, got, want)
		}
	}
}

// A relative TESLA_MCP_HOME would make uninstall delete a folder under the
// current directory.
func TestRunAgentsRefusesRelativeDataDir(t *testing.T) {
	var out bytes.Buffer
	err := runAgents(context.Background(), tesla.Paths{Dir: "rel/tesla"}, nil, true, &out)
	if err == nil || !strings.Contains(err.Error(), "absolute") {
		t.Errorf("err = %v", err)
	}
}

// Bad arguments are refused before anything on the machine is touched.
func TestRunAgentsRejectsBadArguments(t *testing.T) {
	paths := tesla.Paths{Dir: t.TempDir()}
	for _, tc := range []struct {
		args   []string
		remove bool
	}{
		{[]string{"extra"}, false},
		{[]string{"--agents", "vim"}, false},
		{[]string{"--agents", "vim"}, true},
		{[]string{"--command", "/bin/teslactl"}, true}, // uninstall has no --command
	} {
		var out bytes.Buffer
		if err := runAgents(context.Background(), paths, tc.args, tc.remove, &out); err == nil {
			t.Errorf("%v (remove=%v): want an error", tc.args, tc.remove)
		}
	}
}
