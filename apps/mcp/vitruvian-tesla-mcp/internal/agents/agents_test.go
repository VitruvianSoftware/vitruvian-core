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

package agents

import (
	"context"
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"testing/fstest"
)

const teslactl = "/opt/bin/teslactl"

var plugin = fstest.MapFS{
	"plugin.json":                   {Data: []byte(`{"name":"vitruvian-tesla-mcp","version":"0.1.0","description":"Tesla control"}`)},
	"icon.svg":                      {Data: []byte(`<svg/>`)},
	".claude-plugin/plugin.json":    {Data: []byte(`{"name":"vitruvian-tesla-mcp","version":"0.1.0","description":"d","author":{"name":"V"}}`)},
	".codex-plugin/plugin.json":     {Data: []byte(`{"name":"vitruvian-tesla-mcp","version":"0.1.0","description":"d"}`)},
	".mcp.json":                     {Data: []byte(`{"mcpServers":{}}`)},
	"skills/tesla-setup/SKILL.md":   {Data: []byte("---\nname: tesla-setup\n---\nRun teslactl doctor.\n")},
	"skills/tesla-control/SKILL.md": {Data: []byte("---\nname: tesla-control\n---\nUse teslactl.\n")},
	"sidecars/panel/sidecar.json":   {Data: []byte(`{"command":"node","args":["main.mjs"],"has_web_ui":true}`)},
	"sidecars/panel/main.mjs":       {Data: []byte("// sidecar\n")},
}

// fakeAgents stands in for the claude, opencode, codex and gemini programs,
// keeping just enough state to answer the list commands.
type fakeAgents struct {
	t            *testing.T
	markets      map[string]string // name -> folder
	plugins      map[string]bool   // id -> installed
	codexMarkets map[string]string // name -> folder
	codexPlugins map[string]bool   // id -> installed
	geminiHome   string            // if set, link/uninstall creates/removes symlink under ~/.gemini/extensions
	calls        []string
	failOn       string
	onPath       map[string]bool
	openCode     string // the config file `opencode mcp add` writes to
}

func newFake(t *testing.T, onPath ...string) *fakeAgents {
	f := &fakeAgents{
		t:            t,
		markets:      map[string]string{},
		plugins:      map[string]bool{},
		codexMarkets: map[string]string{},
		codexPlugins: map[string]bool{},
		onPath:       map[string]bool{},
	}
	for _, p := range onPath {
		f.onPath[p] = true
	}
	return f
}

func (f *fakeAgents) lookPath(name string) (string, error) {
	if f.onPath[name] {
		return "/fake/" + name, nil
	}
	return "", errors.New("not found")
}

func (f *fakeAgents) run(_ context.Context, name string, args ...string) ([]byte, error) {
	call := filepath.Base(name) + " " + strings.Join(args, " ")
	f.calls = append(f.calls, call)
	if f.failOn != "" && strings.HasPrefix(call, f.failOn) {
		return nil, errors.New("boom")
	}
	switch {
	case call == "claude plugin marketplace list --json":
		var out []map[string]string
		for n, p := range f.markets {
			out = append(out, map[string]string{"name": n, "source": "directory", "path": p})
		}
		return json.Marshal(out)
	case call == "claude plugin list --json":
		var out []map[string]string
		for id, ok := range f.plugins {
			if ok {
				out = append(out, map[string]string{"id": id, "scope": "user"})
			}
		}
		return json.Marshal(out)
	case strings.HasPrefix(call, "claude plugin marketplace add "):
		f.markets[Name] = args[3]
	case strings.HasPrefix(call, "claude plugin marketplace remove "):
		delete(f.markets, args[3])
	case strings.HasPrefix(call, "claude plugin install "):
		f.plugins[args[2]] = true
	case strings.HasPrefix(call, "claude plugin uninstall "):
		delete(f.plugins, args[2])
	case strings.HasPrefix(call, "opencode mcp add "):
		if f.openCode != "" {
			entry := `{
  "mcp": {
    "servers": {
      "` + Name + `": { "type": "local", "command": ["` + args[5] + `", "mcp"] }
    }
  }
}
`
			if err := os.MkdirAll(filepath.Dir(f.openCode), 0o755); err != nil {
				f.t.Fatal(err)
			}
			if err := os.WriteFile(f.openCode, []byte(entry), 0o600); err != nil {
				f.t.Fatal(err)
			}
		}
	case call == "codex plugin marketplace list":
		if len(f.codexMarkets) == 0 {
			return []byte("No plugin marketplaces configured.\n"), nil
		}
		var b strings.Builder
		b.WriteString("MARKETPLACE  ROOT\n")
		for n, p := range f.codexMarkets {
			b.WriteString(n + "  " + p + "\n")
		}
		return []byte(b.String()), nil
	case call == "codex plugin list --json":
		var list []map[string]string
		for id, ok := range f.codexPlugins {
			if ok {
				list = append(list, map[string]string{"pluginId": id})
			}
		}
		return json.Marshal(map[string]any{"installed": list})
	case strings.HasPrefix(call, "codex plugin marketplace add "):
		f.codexMarkets[Name] = args[3]
	case strings.HasPrefix(call, "codex plugin marketplace remove "):
		delete(f.codexMarkets, args[3])
	case strings.HasPrefix(call, "codex plugin add "):
		f.codexPlugins[args[2]] = true
	case strings.HasPrefix(call, "codex plugin remove "):
		delete(f.codexPlugins, args[2])
	case strings.HasPrefix(call, "gemini extensions link "):
		if f.geminiHome != "" {
			src := args[len(args)-1]
			dst := filepath.Join(f.geminiHome, ".gemini", "extensions", Name)
			if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
				f.t.Fatal(err)
			}
			_ = os.RemoveAll(dst)
			if err := os.Symlink(src, dst); err != nil {
				f.t.Fatal(err)
			}
		}
	case strings.HasPrefix(call, "gemini extensions uninstall "):
		if f.geminiHome != "" {
			_ = os.RemoveAll(filepath.Join(f.geminiHome, ".gemini", "extensions", args[2]))
		}
	default:
		f.t.Fatalf("unexpected command %q", call)
	}
	return nil, nil
}

func newInstaller(t *testing.T, f *fakeAgents) *Installer {
	home := t.TempDir()
	f.geminiHome = home
	return &Installer{
		Home:       home,
		DataDir:    filepath.Join(home, ".config", "vitruvian", "tesla-mcp"),
		DesktopDir: filepath.Join(home, "ClaudeDesktop"),
		Command:    teslactl,
		Plugin:     plugin,
		Run:        f.run,
		LookPath:   f.lookPath,
	}
}

func outcomes(results []Result) map[Agent]Outcome {
	out := map[Agent]Outcome{}
	for _, r := range results {
		out[r.Agent] = r.Outcome
	}
	return out
}

func readJSON(t *testing.T, name string) map[string]any {
	t.Helper()
	data, err := os.ReadFile(name)
	if err != nil {
		t.Fatal(err)
	}
	var m map[string]any
	if err := json.Unmarshal(data, &m); err != nil {
		t.Fatalf("%s: %v", name, err)
	}
	return m
}

func wantServer(t *testing.T, name, key string) {
	t.Helper()
	server, _ := readJSON(t, name)["mcpServers"].(map[string]any)[key].(map[string]any)
	if server["command"] != teslactl || !reflect.DeepEqual(server["args"], []any{"mcp"}) {
		t.Errorf("%s: server = %v, want %s mcp", name, server, teslactl)
	}
}

func TestParseAgents(t *testing.T) {
	for in, want := range map[string][]Agent{
		"":                                 All,
		"all":                              All,
		"opencode":                         {OpenCode},
		"codex,claude-desktop,gemini-cli":  {Codex, ClaudeDesktop, Gemini},
		" Claude-Code , opencode,opencode": {ClaudeCode, OpenCode},
	} {
		got, err := ParseAgents(in)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("ParseAgents(%q) = %v, %v; want %v", in, got, err, want)
		}
	}
	for _, bad := range []string{"cursor", ",", "claude-code,vim"} {
		if _, err := ParseAgents(bad); err == nil {
			t.Errorf("ParseAgents(%q): want an error", bad)
		}
	}
}

func TestInstallAllAgents(t *testing.T) {
	f := newFake(t, "claude", "agy", "opencode", "codex", "gemini")
	in := newInstaller(t, f)
	f.openCode = filepath.Join(in.Home, ".config", "opencode", "opencode.jsonc")
	if err := os.MkdirAll(in.desktopDir(), 0o755); err != nil {
		t.Fatal(err)
	}

	results := in.Install(context.Background(), All)
	for _, r := range results {
		if r.Outcome != Installed {
			t.Fatalf("%s: %s %s", r.Agent, r.Outcome, r.Detail)
		}
	}

	// Claude Code: a marketplace folder with the plugin, its server and skills.
	dir := in.claudeDir()
	market := readJSON(t, filepath.Join(dir, ".claude-plugin", "marketplace.json"))
	entry := market["plugins"].([]any)[0].(map[string]any)
	if market["name"] != Name || entry["source"] != "./plugin" || entry["version"] != "0.1.0" {
		t.Errorf("marketplace.json = %v", market)
	}
	wantServer(t, filepath.Join(dir, "plugin", ".mcp.json"), Name)
	for _, p := range []string{"plugin/.claude-plugin/plugin.json", "plugin/skills/tesla-setup/SKILL.md", "plugin/skills/tesla-control/SKILL.md"} {
		if _, err := os.Stat(filepath.Join(dir, p)); err != nil {
			t.Error(err)
		}
	}
	if f.markets[Name] != dir || !f.plugins[Name+"@"+Name] {
		t.Errorf("claude state: markets=%v plugins=%v", f.markets, f.plugins)
	}

	// Antigravity: the plugin folder, with mcp_config.json, icon, sidecar, and no .mcp.json.
	ag := in.antigravityDir()
	wantServer(t, filepath.Join(ag, "mcp_config.json"), AntigravityServer)
	if _, err := os.Stat(filepath.Join(ag, ".mcp.json")); !os.IsNotExist(err) {
		t.Error("Antigravity got an .mcp.json it never reads")
	}
	if readJSON(t, filepath.Join(ag, "plugin.json"))["name"] != Name {
		t.Error("Antigravity plugin.json missing")
	}
	if _, err := os.Stat(filepath.Join(ag, "icon.svg")); err != nil {
		t.Error("Antigravity icon.svg missing")
	}
	sidecar := readJSON(t, filepath.Join(ag, "sidecars", "panel", "sidecar.json"))
	if !reflect.DeepEqual(sidecar["args"], []any{"main.mjs", "--teslactl", teslactl}) {
		t.Errorf("sidecar args = %v", sidecar["args"])
	}

	// OpenCode: its own command adds the server; the skills are copied.
	wantCall := "opencode mcp add --global " + Name + " -- " + teslactl + " mcp"
	if !contains(f.calls, wantCall) {
		t.Errorf("calls %v, want %q", f.calls, wantCall)
	}
	for _, s := range []string{"tesla-setup", "tesla-control"} {
		for _, f := range []string{"SKILL.md", skillMarker} {
			if _, err := os.Stat(filepath.Join(in.Home, ".config", "opencode", "skills", s, f)); err != nil {
				t.Error(err)
			}
		}
	}

	// Codex: marketplace + plugin installed.
	cd := in.codexDir()
	wantServer(t, filepath.Join(cd, "plugins", Name, ".mcp.json"), Name)
	if _, err := os.Stat(filepath.Join(cd, ".agents", "plugins", "marketplace.json")); err != nil {
		t.Error(err)
	}
	if f.codexMarkets[Name] != cd || !f.codexPlugins[Name+"@"+Name] {
		t.Errorf("codex state: markets=%v plugins=%v", f.codexMarkets, f.codexPlugins)
	}

	// Claude Desktop: config entry written.
	wantServer(t, in.desktopConfig(), Name)

	// Gemini CLI: source built and linked.
	gs := in.geminiSource()
	wantServer(t, filepath.Join(gs, "gemini-extension.json"), Name)
	if data, err := os.ReadFile(filepath.Join(gs, "GEMINI.md")); err != nil || !strings.Contains(string(data), "Use teslactl.") {
		t.Errorf("GEMINI.md: err=%v data=%q", err, data)
	}
	if target, err := os.Readlink(in.geminiDir()); err != nil || !samePath(target, gs) {
		t.Errorf("gemini link = %q, %v; want %q", target, err, gs)
	}

	// A second run changes nothing for Claude/Codex marketplaces and Gemini link.
	f.calls = nil
	for _, r := range in.Install(context.Background(), All) {
		if r.Outcome != Installed {
			t.Fatalf("second run %s: %s %s", r.Agent, r.Outcome, r.Detail)
		}
	}
	for _, c := range f.calls {
		if strings.Contains(c, "marketplace add") || strings.Contains(c, "marketplace remove") || strings.Contains(c, "extensions link") {
			t.Errorf("second run re-registered marketplace/link: %v", f.calls)
		}
	}
}

func TestInstallMovesClaudeMarketplaceFromElsewhere(t *testing.T) {
	f := newFake(t, "claude")
	f.markets[Name] = "/src/vitruvian-core/apps/mcp/vitruvian-tesla-mcp"
	f.plugins[Name+"@"+Name] = true
	in := newInstaller(t, f)

	results := in.Install(context.Background(), []Agent{ClaudeCode})
	if results[0].Outcome != Installed {
		t.Fatalf("%+v", results[0])
	}
	want := []string{
		"claude plugin marketplace list --json",
		"claude plugin marketplace remove " + Name,
		"claude plugin marketplace add " + in.claudeDir(),
		"claude plugin install " + Name + "@" + Name + " --scope user",
	}
	if !reflect.DeepEqual(f.calls, want) {
		t.Errorf("calls:\n%s\nwant:\n%s", strings.Join(f.calls, "\n"), strings.Join(want, "\n"))
	}
}

func TestInstallSkipsMissingAgents(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	got := outcomes(in.Install(context.Background(), All))
	want := map[Agent]Outcome{
		ClaudeCode:    Skipped,
		Antigravity:   Skipped,
		OpenCode:      Skipped,
		Codex:         Skipped,
		ClaudeDesktop: Skipped,
		Gemini:        Skipped,
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("got %v", got)
	}
	if len(f.calls) != 0 {
		t.Errorf("ran %v", f.calls)
	}
	if _, err := os.Stat(filepath.Join(in.Home, ".gemini")); !os.IsNotExist(err) {
		t.Error("created ~/.gemini for an agent that is not installed")
	}
}

func TestInstallAntigravityWithoutAgyButWithGeminiFolder(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	if err := os.MkdirAll(filepath.Join(in.Home, ".gemini"), 0o755); err != nil {
		t.Fatal(err)
	}
	if r := in.Install(context.Background(), []Agent{Antigravity})[0]; r.Outcome != Installed {
		t.Fatalf("%+v", r)
	}
}

func TestInstallLeavesOtherPeoplesFoldersAlone(t *testing.T) {
	f := newFake(t, "agy", "opencode")
	in := newInstaller(t, f)

	agDir := in.antigravityDir()
	writeTestFile(t, filepath.Join(agDir, "plugin.json"), `{"name":"someone-else"}`)
	skill := filepath.Join(in.Home, ".config", "opencode", "skills", "tesla-setup")
	writeTestFile(t, filepath.Join(skill, "SKILL.md"), "an unrelated skill that runs teslactl")

	got := outcomes(in.Install(context.Background(), []Agent{Antigravity, OpenCode}))
	if got[Antigravity] != Failed || got[OpenCode] != Failed {
		t.Fatalf("got %v, want both failed", got)
	}
	if data, _ := os.ReadFile(filepath.Join(agDir, "plugin.json")); string(data) != `{"name":"someone-else"}` {
		t.Error("overwrote another plugin's folder")
	}
	if data, _ := os.ReadFile(filepath.Join(skill, "SKILL.md")); string(data) != "an unrelated skill that runs teslactl" {
		t.Error("overwrote another skill")
	}
	if contains(f.calls, "opencode mcp add --global "+Name+" -- "+teslactl+" mcp") {
		t.Error("changed OpenCode's config even though the skills could not be written")
	}
}

// A link into a repository checkout, the likeliest hand install, is removed
// by uninstall; the checkout itself is untouched.
func TestSkillLinkIntoACheckoutIsOurs(t *testing.T) {
	f := newFake(t, "opencode")
	in := newInstaller(t, f)
	checkout := filepath.Join(in.Home, "src", "apps", "mcp", Name, "plugin", "skills", "tesla-setup")
	writeTestFile(t, filepath.Join(checkout, "SKILL.md"), "from the checkout")
	link := filepath.Join(in.openCodeSkillsDir(), "tesla-setup")
	if err := os.MkdirAll(filepath.Dir(link), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(checkout, link); err != nil {
		t.Fatal(err)
	}
	if r := in.Uninstall(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Removed {
		t.Fatalf("%+v", r)
	}
	if _, err := os.Lstat(link); !os.IsNotExist(err) {
		t.Error("link still there")
	}
	if data, _ := os.ReadFile(filepath.Join(checkout, "SKILL.md")); string(data) != "from the checkout" {
		t.Error("uninstall touched the checkout")
	}
}

func TestInstallReplacesOldSkillLinks(t *testing.T) {
	f := newFake(t, "opencode")
	in := newInstaller(t, f)
	skills := filepath.Join(in.Home, ".config", "opencode", "skills")
	if err := os.MkdirAll(skills, 0o755); err != nil {
		t.Fatal(err)
	}
	// A link left by a hand install, pointing into the Antigravity copy.
	target := filepath.Join(in.Home, ".gemini", "config", "plugins", Name, "skills", "tesla-setup")
	if err := os.Symlink(target, filepath.Join(skills, "tesla-setup")); err != nil {
		t.Fatal(err)
	}
	if r := in.Install(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Installed {
		t.Fatalf("%+v", r)
	}
	info, err := os.Lstat(filepath.Join(skills, "tesla-setup"))
	if err != nil || info.Mode()&os.ModeSymlink != 0 || !info.IsDir() {
		t.Errorf("tesla-setup is still a link or missing: %v %v", info, err)
	}
}

func TestInstallRefusesRelativeCommand(t *testing.T) {
	f := newFake(t, "agy", "claude", "opencode", "codex", "gemini")
	in := newInstaller(t, f)
	if err := os.MkdirAll(in.desktopDir(), 0o755); err != nil {
		t.Fatal(err)
	}
	in.Command = "teslactl"
	for _, r := range in.Install(context.Background(), All) {
		if r.Outcome != Failed {
			t.Errorf("%s: %s, want failed", r.Agent, r.Outcome)
		}
	}
}

func TestInstallReportsCommandFailure(t *testing.T) {
	f := newFake(t, "claude")
	f.failOn = "claude plugin install"
	in := newInstaller(t, f)
	r := in.Install(context.Background(), []Agent{ClaudeCode})[0]
	if r.Outcome != Failed || !strings.Contains(r.Detail, "boom") {
		t.Errorf("%+v", r)
	}
}

func TestUninstallAfterInstall(t *testing.T) {
	f := newFake(t, "claude", "agy", "opencode", "codex", "gemini")
	in := newInstaller(t, f)
	if err := os.MkdirAll(in.desktopDir(), 0o755); err != nil {
		t.Fatal(err)
	}
	f.openCode = filepath.Join(in.Home, ".config", "opencode", "opencode.jsonc")
	for _, r := range in.Install(context.Background(), All) {
		if r.Outcome != Installed {
			t.Fatalf("%s: %s %s", r.Agent, r.Outcome, r.Detail)
		}
	}
	// Another server and a comment in OpenCode's file must survive.
	cfg, _ := os.ReadFile(f.openCode)
	cfg = []byte(strings.Replace(string(cfg), `"servers": {`, `"servers": {
      // keep me
      "other": { "type": "local", "command": ["x"] },`, 1))
	writeTestFile(t, f.openCode, string(cfg))

	for _, r := range in.Uninstall(context.Background(), All) {
		if r.Outcome != Removed {
			t.Errorf("%s: %s %s", r.Agent, r.Outcome, r.Detail)
		}
	}
	if len(f.markets) != 0 || len(f.plugins) != 0 || len(f.codexMarkets) != 0 || len(f.codexPlugins) != 0 {
		t.Errorf("state left: claude=%v/%v codex=%v/%v", f.markets, f.plugins, f.codexMarkets, f.codexPlugins)
	}
	for _, gone := range []string{
		filepath.Dir(in.claudeDir()), in.antigravityDir(), in.codexDir(), in.geminiDir(), in.geminiSource(),
		filepath.Join(in.Home, ".config", "opencode", "skills", "tesla-setup"),
		filepath.Join(in.Home, ".config", "opencode", "skills", "tesla-control"),
	} {
		if _, err := os.Lstat(gone); !os.IsNotExist(err) {
			t.Errorf("%s still there", gone)
		}
	}
	after, _ := os.ReadFile(f.openCode)
	if strings.Contains(string(after), Name) || !strings.Contains(string(after), "// keep me") || !strings.Contains(string(after), `"other"`) {
		t.Errorf("opencode config after uninstall:\n%s", after)
	}

	// Again: nothing left to do.
	for _, r := range in.Uninstall(context.Background(), All) {
		if r.Outcome != Skipped {
			t.Errorf("second uninstall %s: %s %s", r.Agent, r.Outcome, r.Detail)
		}
	}
}

func TestUninstallClaudeWithoutClaudeOnPath(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	writeTestFile(t, filepath.Join(in.claudeDir(), "plugin", ".mcp.json"), "{}")
	r := in.Uninstall(context.Background(), []Agent{ClaudeCode})[0]
	if r.Outcome != Removed {
		t.Fatalf("%+v", r)
	}
	if _, err := os.Stat(in.claudeDir()); !os.IsNotExist(err) {
		t.Error("marketplace folder still there")
	}
}

func TestUninstallOpenCodeBrokenConfigFailsSafe(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	file := filepath.Join(in.Home, ".config", "opencode", "opencode.jsonc")
	broken := `{"mcp": {"servers": {"` + Name + `": {"type": "local"` // cut off
	writeTestFile(t, file, broken)
	r := in.Uninstall(context.Background(), []Agent{OpenCode})[0]
	if r.Outcome != Failed || !strings.Contains(r.Detail, "by hand") {
		t.Errorf("%+v", r)
	}
	if data, _ := os.ReadFile(file); string(data) != broken {
		t.Error("changed a file it could not read")
	}
}

func TestUninstallHonoursXDGConfigHome(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	in.ConfigHome = filepath.Join(in.Home, "xdg")
	file := filepath.Join(in.ConfigHome, "opencode", "opencode.json")
	writeTestFile(t, file, `{"mcp": {"`+Name+`": {"type": "local"}, "b": {}}}`)
	if r := in.Uninstall(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Removed {
		t.Fatalf("%+v", r)
	}
	if data, _ := os.ReadFile(file); string(data) != `{"mcp": {"b": {}}}` {
		t.Errorf("got %s", data)
	}
}

func TestInstallReportsAndRestoresAMovedMarketplace(t *testing.T) {
	old := "/src/vitruvian-core/apps/mcp/vitruvian-tesla-mcp"

	f := newFake(t, "claude")
	f.markets[Name] = old
	in := newInstaller(t, f)
	r := in.Install(context.Background(), []Agent{ClaudeCode})[0]
	if r.Outcome != Installed || !strings.Contains(r.Detail, "replaced the marketplace registered from "+old) {
		t.Errorf("move not reported: %+v", r)
	}

	// If registering the new folder fails, the old registration comes back.
	f = newFake(t, "claude")
	f.markets[Name] = old
	in = newInstaller(t, f)
	f.failOn = "claude plugin marketplace add " + in.claudeDir()
	r = in.Install(context.Background(), []Agent{ClaudeCode})[0]
	if r.Outcome != Failed || !strings.Contains(r.Detail, "registered again") {
		t.Errorf("%+v", r)
	}
	if f.markets[Name] != old {
		t.Errorf("old marketplace not restored: %v", f.markets)
	}
}

func TestUninstallLeavesAForeignClaudeMarketplace(t *testing.T) {
	f := newFake(t, "claude")
	checkout := "/src/vitruvian-core/apps/mcp/vitruvian-tesla-mcp"
	f.markets[Name] = checkout
	f.plugins[Name+"@"+Name] = true
	in := newInstaller(t, f)
	r := in.Uninstall(context.Background(), []Agent{ClaudeCode})[0]
	if r.Outcome != Skipped || !strings.Contains(r.Detail, checkout) {
		t.Errorf("%+v", r)
	}
	if f.markets[Name] != checkout || !f.plugins[Name+"@"+Name] {
		t.Errorf("removed someone else's registration: %v %v", f.markets, f.plugins)
	}
}

func TestRelativeFoldersAreRefused(t *testing.T) {
	for _, mutate := range []func(*Installer){
		func(in *Installer) { in.DataDir = "agents-here" },
		func(in *Installer) { in.Home = "home" },
		func(in *Installer) { in.ConfigHome = "xdg" },
	} {
		f := newFake(t, "claude", "agy", "opencode")
		in := newInstaller(t, f)
		mutate(in)
		for _, r := range append(in.Install(context.Background(), All), in.Uninstall(context.Background(), All)...) {
			if r.Outcome != Failed || !strings.Contains(r.Detail, "absolute") {
				t.Errorf("%s: %+v", r.Agent, r)
			}
		}
		if len(f.calls) != 0 {
			t.Errorf("ran %v", f.calls)
		}
	}
}

func TestUninstallEditsASymlinkedOpenCodeConfigWhereItPoints(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	real := filepath.Join(in.Home, "dotfiles", "opencode.jsonc")
	writeTestFile(t, real, `{"mcp": {"servers": {"`+Name+`": {}, "b": {}}}}`)
	link := filepath.Join(in.Home, ".config", "opencode", "opencode.jsonc")
	if err := os.MkdirAll(filepath.Dir(link), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(real, link); err != nil {
		t.Fatal(err)
	}
	if r := in.Uninstall(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Removed {
		t.Fatalf("%+v", r)
	}
	if info, err := os.Lstat(link); err != nil || info.Mode()&os.ModeSymlink == 0 {
		t.Error("the config link was replaced by a file")
	}
	if data, _ := os.ReadFile(real); string(data) != `{"mcp": {"servers": {"b": {}}}}` {
		t.Errorf("target: %s", data)
	}
}

func TestUninstallOpenCodeChecksSkillsBeforeEditingTheConfig(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	file := filepath.Join(in.Home, ".config", "opencode", "opencode.jsonc")
	cfg := `{"mcp": {"servers": {"` + Name + `": {}}}}`
	writeTestFile(t, file, cfg)
	writeTestFile(t, filepath.Join(in.openCodeSkillsDir(), "tesla-control", "SKILL.md"), "someone else's")
	if r := in.Uninstall(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Failed {
		t.Fatalf("%+v", r)
	}
	if data, _ := os.ReadFile(file); string(data) != cfg {
		t.Error("edited the config before refusing")
	}
}

func TestOldSkillsAreCleanedUp(t *testing.T) {
	f := newFake(t, "opencode")
	in := newInstaller(t, f)
	root := in.openCodeSkillsDir()
	writeTestFile(t, filepath.Join(root, "tesla-old", "SKILL.md"), "old")
	writeTestFile(t, filepath.Join(root, "tesla-old", skillMarker), skillMarkerNote)
	writeTestFile(t, filepath.Join(root, "unrelated", "SKILL.md"), "keep")

	r := in.Install(context.Background(), []Agent{OpenCode})[0]
	if r.Outcome != Installed || !strings.Contains(r.Detail, "removed old skills tesla-old") {
		t.Errorf("%+v", r)
	}
	if _, err := os.Stat(filepath.Join(root, "tesla-old")); !os.IsNotExist(err) {
		t.Error("old skill kept on install")
	}

	writeTestFile(t, filepath.Join(root, "tesla-older", skillMarker), skillMarkerNote)
	if r := in.Uninstall(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Removed {
		t.Errorf("%+v", r)
	}
	if _, err := os.Stat(filepath.Join(root, "tesla-older")); !os.IsNotExist(err) {
		t.Error("old skill kept on uninstall")
	}
	if _, err := os.Stat(filepath.Join(root, "unrelated", "SKILL.md")); err != nil {
		t.Error("removed an unrelated skill")
	}
}

func TestAntigravityLinkIsLeftAlone(t *testing.T) {
	f := newFake(t, "agy")
	in := newInstaller(t, f)
	target := filepath.Join(in.Home, "src", "plugin")
	writeTestFile(t, filepath.Join(target, "plugin.json"), `{"name":"`+Name+`"}`)
	dir := in.antigravityDir()
	if err := os.MkdirAll(filepath.Dir(dir), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(target, dir); err != nil {
		t.Fatal(err)
	}
	for _, r := range append(in.Install(context.Background(), []Agent{Antigravity}), in.Uninstall(context.Background(), []Agent{Antigravity})...) {
		if r.Outcome != Failed || !strings.Contains(r.Detail, "link") {
			t.Errorf("%+v", r)
		}
	}
	if info, err := os.Lstat(dir); err != nil || info.Mode()&os.ModeSymlink == 0 {
		t.Error("the link was replaced")
	}
}

func TestReplaceDirKeepsTheOldFolderOnFailure(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "skill")
	writeTestFile(t, filepath.Join(dir, "SKILL.md"), "old")
	err := replaceDir(dir, func(tmp string) error {
		writeTestFile(t, filepath.Join(tmp, "SKILL.md"), "half")
		return errors.New("disk full")
	})
	if err == nil {
		t.Fatal("want the error")
	}
	if data, _ := os.ReadFile(filepath.Join(dir, "SKILL.md")); string(data) != "old" {
		t.Errorf("old folder changed: %q", data)
	}
	entries, _ := os.ReadDir(root)
	if len(entries) != 1 {
		t.Errorf("temporary folder left behind: %v", entries)
	}
}

// failingFS fails to open one file, like a disk error part way through a copy.
type failingFS struct {
	fs.FS
	bad string
}

func (f failingFS) Open(name string) (fs.File, error) {
	if name == f.bad {
		return nil, errors.New("read error")
	}
	return f.FS.Open(name)
}

// A copy that fails part way leaves the installed skill as it was, still
// marked, so the next install replaces it.
func TestOpenCodeInstallSurvivesAFailedSkillCopy(t *testing.T) {
	f := newFake(t, "opencode")
	in := newInstaller(t, f)
	if r := in.Install(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Installed {
		t.Fatalf("%+v", r)
	}
	skill := filepath.Join(in.openCodeSkillsDir(), "tesla-control")
	writeTestFile(t, filepath.Join(skill, "SKILL.md"), "previous version")

	in.Plugin = failingFS{FS: plugin, bad: "skills/tesla-control/SKILL.md"}
	if r := in.Install(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Failed {
		t.Fatalf("want failed, got %+v", r)
	}
	if data, _ := os.ReadFile(filepath.Join(skill, "SKILL.md")); string(data) != "previous version" {
		t.Errorf("installed skill changed by a failed copy: %q", data)
	}
	if _, err := os.Stat(filepath.Join(skill, skillMarker)); err != nil {
		t.Error("marker lost, so a rerun would refuse the folder")
	}

	in.Plugin = plugin
	if r := in.Install(context.Background(), []Agent{OpenCode})[0]; r.Outcome != Installed {
		t.Fatalf("rerun: %+v", r)
	}
	if data, _ := os.ReadFile(filepath.Join(skill, "SKILL.md")); !strings.Contains(string(data), "name: tesla-control") {
		t.Errorf("rerun did not install the skill: %q", data)
	}
}

func TestSkillLinkOwnership(t *testing.T) {
	for target, want := range map[string]bool{
		"/h/.gemini/config/plugins/" + Name + "/skills/tesla-setup":   true,
		"/src/apps/mcp/" + Name + "/plugin/skills/tesla-setup":        true, // a repository checkout
		"/src/apps/mcp/" + Name + "/other/skills/tesla-setup":         false,
		"/src/plugin/skills/tesla-setup":                              false,
		"/src/" + Name + "-fork/skills/tesla-setup":                   false,
		"/h/.gemini/config/plugins/" + Name + "/skills/tesla-control": false, // a different skill
		"/h/notes/" + Name + ".md":                                    false,
	} {
		if got := linksToOurSkill(target, "tesla-setup"); got != want {
			t.Errorf("linksToOurSkill(%q) = %v, want %v", target, got, want)
		}
	}
}

func writeTestFile(t *testing.T, name, data string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(name), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(name, []byte(data), 0o644); err != nil {
		t.Fatal(err)
	}
}

func contains(list []string, s string) bool {
	for _, x := range list {
		if x == s {
			return true
		}
	}
	return false
}

// Antigravity gets the short server name, so every tool's full name fits in
// its 64-character limit; the other agents keep Name. A folder an earlier
// teslactl wrote under the old name is rewritten, leaving one server.
func TestAntigravityServerName(t *testing.T) {
	f := newFake(t, "agy", "claude")
	in := newInstaller(t, f)
	old := filepath.Join(in.antigravityDir(), "mcp_config.json")
	writeTestFile(t, filepath.Join(in.antigravityDir(), "plugin.json"), `{"name":"`+Name+`"}`)
	writeTestFile(t, old, `{"mcpServers":{"`+Name+`":{"command":"`+teslactl+`","args":["mcp"]}}}`)

	got := outcomes(in.Install(context.Background(), []Agent{Antigravity, ClaudeCode}))
	if got[Antigravity] != Installed || got[ClaudeCode] != Installed {
		t.Fatalf("got %v", got)
	}
	servers := func(file string) []string {
		var names []string
		for k := range readJSON(t, file)["mcpServers"].(map[string]any) {
			names = append(names, k)
		}
		return names
	}
	if s := servers(old); !reflect.DeepEqual(s, []string{AntigravityServer}) {
		t.Errorf("Antigravity servers %v, want [%s]", s, AntigravityServer)
	}
	if s := servers(filepath.Join(in.claudeDir(), "plugin", ".mcp.json")); !reflect.DeepEqual(s, []string{Name}) {
		t.Errorf("Claude Code servers %v, want [%s]", s, Name)
	}
	if r := in.Uninstall(context.Background(), []Agent{Antigravity})[0]; r.Outcome != Removed {
		t.Fatalf("uninstall: %+v", r)
	}
	if _, err := os.Stat(in.antigravityDir()); !os.IsNotExist(err) {
		t.Error("uninstall left the Antigravity folder")
	}
}

func TestCodexInstallAndUninstallOwnership(t *testing.T) {
	f := newFake(t, "codex")
	in := newInstaller(t, f)
	f.codexMarkets[Name] = "/elsewhere/codex"
	if r := in.Install(context.Background(), []Agent{Codex})[0]; r.Outcome != Failed {
		t.Fatalf("foreign marketplace should fail: %+v", r)
	}
	if r := in.Uninstall(context.Background(), []Agent{Codex})[0]; r.Outcome != Skipped {
		t.Fatalf("foreign marketplace uninstall should skip: %+v", r)
	}

	delete(f.codexMarkets, Name)
	if r := in.Install(context.Background(), []Agent{Codex})[0]; r.Outcome != Installed {
		t.Fatalf("install: %+v", r)
	}
	if r := in.Uninstall(context.Background(), []Agent{Codex})[0]; r.Outcome != Removed {
		t.Fatalf("uninstall: %+v", r)
	}
	if _, err := os.Stat(in.codexDir()); !os.IsNotExist(err) {
		t.Error("uninstall left Codex dir behind")
	}
}

func TestClaudeDesktopOwnershipAndComments(t *testing.T) {
	f := newFake(t)
	in := newInstaller(t, f)
	if err := os.MkdirAll(in.desktopDir(), 0o755); err != nil {
		t.Fatal(err)
	}
	cfg := `{
  // User comment.
  "mcpServers": {
    "other": { "command": "/bin/other" }
  }
}
`
	writeTestFile(t, in.desktopConfig(), cfg)
	if r := in.Install(context.Background(), []Agent{ClaudeDesktop})[0]; r.Outcome != Installed {
		t.Fatalf("install: %+v", r)
	}
	data, _ := os.ReadFile(in.desktopConfig())
	if !strings.Contains(string(data), "// User comment.") || !strings.Contains(string(data), teslactl) {
		t.Fatalf("unexpected config:\n%s", data)
	}
	if r := in.Uninstall(context.Background(), []Agent{ClaudeDesktop})[0]; r.Outcome != Removed {
		t.Fatalf("uninstall: %+v", r)
	}
	data, _ = os.ReadFile(in.desktopConfig())
	if strings.Contains(string(data), teslactl) || !strings.Contains(string(data), "// User comment.") {
		t.Fatalf("after uninstall:\n%s", data)
	}

	// Foreign entry is left untouched.
	foreign := `{"mcpServers":{"` + Name + `":{"command":"/usr/bin/custom","args":["serve"]}}}`
	writeTestFile(t, in.desktopConfig(), foreign)
	if r := in.Install(context.Background(), []Agent{ClaudeDesktop})[0]; r.Outcome != Failed {
		t.Fatalf("foreign install should fail: %+v", r)
	}
	if r := in.Uninstall(context.Background(), []Agent{ClaudeDesktop})[0]; r.Outcome != Skipped {
		t.Fatalf("foreign uninstall should skip: %+v", r)
	}
	if after, _ := os.ReadFile(in.desktopConfig()); string(after) != foreign {
		t.Fatalf("modified foreign entry: %s", after)
	}
}

func TestGeminiInstallAndUninstallOwnership(t *testing.T) {
	f := newFake(t, "gemini")
	in := newInstaller(t, f)

	// Foreign directory is left untouched.
	writeTestFile(t, filepath.Join(in.geminiDir(), "gemini-extension.json"), `{"name":"custom"}`)
	if r := in.Install(context.Background(), []Agent{Gemini})[0]; r.Outcome != Failed {
		t.Fatalf("foreign install should fail: %+v", r)
	}
	if r := in.Uninstall(context.Background(), []Agent{Gemini})[0]; r.Outcome != Failed {
		t.Fatalf("foreign uninstall should fail: %+v", r)
	}
	_ = os.RemoveAll(in.geminiDir())

	if r := in.Install(context.Background(), []Agent{Gemini})[0]; r.Outcome != Installed {
		t.Fatalf("install: %+v", r)
	}
	if r := in.Uninstall(context.Background(), []Agent{Gemini})[0]; r.Outcome != Removed {
		t.Fatalf("uninstall: %+v", r)
	}
	if _, err := os.Lstat(in.geminiDir()); !os.IsNotExist(err) {
		t.Error("uninstall left gemini link")
	}
	if _, err := os.Lstat(in.geminiSource()); !os.IsNotExist(err) {
		t.Error("uninstall left gemini source")
	}
}
