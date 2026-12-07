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

// Package agents installs the Tesla plugin into the AI agents on this machine
// (Claude Code, Antigravity, OpenCode) and removes it again.
//
// Every agent gets the same skills and the same MCP server, pointed at the
// absolute path of the teslactl doing the install, so the agent does not depend
// on PATH. Where an agent has its own installer (Claude Code's plugin commands,
// `opencode mcp add`) it is used, so those agents' settings change through
// their own tools; otherwise the plugin folder is written directly. Uninstall
// also edits OpenCode's config file, removing only this plugin's entry. A
// folder, link or marketplace that is not this plugin's is never overwritten
// or removed.
package agents

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"strings"
	"time"
)

// Name is the plugin's name in every agent, and the MCP server's name in
// every agent but Antigravity.
const Name = "vitruvian-tesla-mcp"

// AntigravityServer is the MCP server's name in Antigravity. Antigravity names
// each tool mcp_<plugin>_<server>_<tool> and drops any name longer than 64
// characters, so with Name as the server name too, set_cabin_temperature came
// to 65 and never loaded. plugin/mcp_config.json must use the same name.
const AntigravityServer = "tesla"

// Agent is one of the agents teslactl knows how to set up.
type Agent string

const (
	ClaudeCode  Agent = "claude-code"
	Antigravity Agent = "antigravity"
	OpenCode    Agent = "opencode"
)

// All is every supported agent, in the order results are reported.
var All = []Agent{ClaudeCode, Antigravity, OpenCode}

// Title is the agent's product name.
func (a Agent) Title() string {
	switch a {
	case ClaudeCode:
		return "Claude Code"
	case Antigravity:
		return "Antigravity"
	case OpenCode:
		return "OpenCode"
	}
	return string(a)
}

// ParseAgents reads a comma-separated list such as "claude-code,opencode".
// Empty or "all" means every agent.
func ParseAgents(list string) ([]Agent, error) {
	list = strings.TrimSpace(list)
	if list == "" || list == "all" {
		return All, nil
	}
	seen := map[Agent]bool{}
	var out []Agent
	for _, part := range strings.Split(list, ",") {
		a := Agent(strings.ToLower(strings.TrimSpace(part)))
		if a == "" || seen[a] {
			continue
		}
		known := false
		for _, k := range All {
			known = known || a == k
		}
		if !known {
			return nil, fmt.Errorf("unknown agent %q: use claude-code, antigravity or opencode", part)
		}
		seen[a] = true
		out = append(out, a)
	}
	if len(out) == 0 {
		return nil, errors.New("no agents given")
	}
	return out, nil
}

// Outcome says what happened to one agent.
type Outcome string

const (
	Installed Outcome = "installed"
	Removed   Outcome = "removed"
	Skipped   Outcome = "skipped"
	Failed    Outcome = "failed"
)

// Result is the outcome for one agent, with a line of detail for the user.
type Result struct {
	Agent   Agent
	Outcome Outcome
	Detail  string
}

// Runner runs a program and returns its standard output. A failure's error
// carries what the program printed.
type Runner func(ctx context.Context, name string, args ...string) ([]byte, error)

// ExecRunner runs real programs, each with a two-minute limit.
func ExecRunner(ctx context.Context, name string, args ...string) ([]byte, error) {
	ctx, cancel := context.WithTimeout(ctx, 2*time.Minute)
	defer cancel()
	cmd := exec.CommandContext(ctx, name, args...)
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		msg := strings.TrimSpace(stderr.String())
		if msg == "" {
			msg = strings.TrimSpace(stdout.String())
		}
		return stdout.Bytes(), fmt.Errorf("%s %s: %w: %s", filepath.Base(name), strings.Join(args, " "), err, msg)
	}
	return stdout.Bytes(), nil
}

// Installer sets up or removes the plugin. Every field is required except
// ConfigHome, which defaults to Home/.config.
type Installer struct {
	Home       string                       // the user's home folder
	ConfigHome string                       // XDG_CONFIG_HOME, if set
	DataDir    string                       // teslactl's own folder; Claude Code's marketplace is kept in it
	Command    string                       // absolute path of the teslactl the agents run (install only)
	Plugin     fs.FS                        // the plugin folder: plugin.json, skills/...
	Run        Runner                       // runs claude and opencode
	LookPath   func(string) (string, error) // finds claude, agy and opencode
}

// Install sets the plugin up in each agent and reports one result per agent.
func (in *Installer) Install(ctx context.Context, agents []Agent) []Result {
	return in.each(agents, func(a Agent) (Outcome, string, error) {
		if err := in.validate(); err != nil {
			return "", "", err
		}
		switch a {
		case ClaudeCode:
			return in.installClaude(ctx)
		case Antigravity:
			return in.installAntigravity()
		default:
			return in.installOpenCode(ctx)
		}
	})
}

// Uninstall removes the plugin from each agent and reports one result per agent.
func (in *Installer) Uninstall(ctx context.Context, agents []Agent) []Result {
	return in.each(agents, func(a Agent) (Outcome, string, error) {
		if err := in.validate(); err != nil {
			return "", "", err
		}
		switch a {
		case ClaudeCode:
			return in.uninstallClaude(ctx)
		case Antigravity:
			return in.uninstallAntigravity()
		default:
			return in.uninstallOpenCode()
		}
	})
}

// validate refuses relative folders: a relative DataDir would make uninstall
// delete a folder under whatever directory it was run from.
func (in *Installer) validate() error {
	for _, d := range []struct{ name, path string }{{"home folder", in.Home}, {"teslactl folder", in.DataDir}} {
		if !filepath.IsAbs(d.path) {
			return fmt.Errorf("the %s must be an absolute path, got %q", d.name, d.path)
		}
	}
	if in.ConfigHome != "" && !filepath.IsAbs(in.ConfigHome) {
		return fmt.Errorf("the config folder must be an absolute path, got %q", in.ConfigHome)
	}
	return nil
}

func (in *Installer) each(agents []Agent, do func(Agent) (Outcome, string, error)) []Result {
	results := make([]Result, 0, len(agents))
	for _, a := range agents {
		outcome, detail, err := do(a)
		if err != nil {
			outcome, detail = Failed, err.Error()
		}
		results = append(results, Result{Agent: a, Outcome: outcome, Detail: detail})
	}
	return results
}

// mcpConfig is the MCP server entry every agent gets, under the given name.
func (in *Installer) mcpConfig(server string) ([]byte, error) {
	if !filepath.IsAbs(in.Command) {
		return nil, fmt.Errorf("the teslactl path must be absolute, got %q", in.Command)
	}
	return marshal(map[string]any{
		"mcpServers": map[string]any{
			server: map[string]any{"command": in.Command, "args": []string{"mcp"}},
		},
	})
}

// ---- Claude Code ------------------------------------------------------------

// claudeDir holds a one-plugin marketplace that Claude Code reads in place.
func (in *Installer) claudeDir() string { return filepath.Join(in.DataDir, "agents", "claude-code") }

func (in *Installer) installClaude(ctx context.Context) (Outcome, string, error) {
	claude, err := in.LookPath("claude")
	if err != nil {
		return Skipped, "claude is not on PATH", nil
	}
	dir := in.claudeDir()
	if err := replaceDir(dir, in.writeClaudeMarketplace); err != nil {
		return "", "", err
	}
	markets, err := in.claudeMarketplaces(ctx, claude)
	if err != nil {
		return "", "", err
	}
	detail := "plugin " + Name + "@" + Name + ", read from " + dir
	where, registered := markets[Name]
	if registered && !samePath(where, dir) {
		// A marketplace of the same name registered from somewhere else, such
		// as a repository checkout. Two cannot share the name, so it moves
		// here; if the move fails, the old one is put back.
		if _, err := in.Run(ctx, claude, "plugin", "marketplace", "remove", Name); err != nil {
			return "", "", err
		}
		if _, err := in.Run(ctx, claude, "plugin", "marketplace", "add", dir); err != nil {
			if _, restoreErr := in.Run(ctx, claude, "plugin", "marketplace", "add", where); restoreErr != nil {
				return "", "", fmt.Errorf("%w; putting back the marketplace at %s also failed: %v", err, where, restoreErr)
			}
			return "", "", fmt.Errorf("%w (the marketplace at %s is registered again)", err, where)
		}
		detail += " (replaced the marketplace registered from " + where + ")"
	} else if !registered {
		if _, err := in.Run(ctx, claude, "plugin", "marketplace", "add", dir); err != nil {
			return "", "", err
		}
	}
	if _, err := in.Run(ctx, claude, "plugin", "install", Name+"@"+Name, "--scope", "user"); err != nil {
		return "", "", err
	}
	return Installed, detail, nil
}

func (in *Installer) uninstallClaude(ctx context.Context) (Outcome, string, error) {
	dir := in.claudeDir()
	_, statErr := os.Stat(dir)
	hadDir := statErr == nil
	claude, err := in.LookPath("claude")
	if err != nil {
		if !hadDir {
			return Skipped, "claude is not on PATH", nil
		}
		if err := os.RemoveAll(dir); err != nil {
			return "", "", err
		}
		_ = os.Remove(filepath.Dir(dir))
		return Removed, "deleted " + dir + " (claude is not on PATH, so its settings were left alone)", nil
	}
	did := hadDir
	markets, err := in.claudeMarketplaces(ctx, claude)
	if err != nil {
		return "", "", err
	}
	if where, ok := markets[Name]; ok && !samePath(where, dir) {
		// Someone registered this plugin from elsewhere, such as a repository
		// checkout. That is theirs to remove.
		if err := os.RemoveAll(dir); err != nil {
			return "", "", err
		}
		_ = os.Remove(filepath.Dir(dir))
		return Skipped, "registered from " + where + ", not by teslactl install, so it was left alone" +
			" (remove it with `claude plugin marketplace remove " + Name + "`)", nil
	}
	installed, err := in.claudePluginInstalled(ctx, claude)
	if err != nil {
		return "", "", err
	}
	if installed {
		if _, err := in.Run(ctx, claude, "plugin", "uninstall", Name+"@"+Name, "--scope", "user"); err != nil {
			return "", "", err
		}
		did = true
	}
	if _, ok := markets[Name]; ok {
		if _, err := in.Run(ctx, claude, "plugin", "marketplace", "remove", Name); err != nil {
			return "", "", err
		}
		did = true
	}
	if err := os.RemoveAll(dir); err != nil {
		return "", "", err
	}
	_ = os.Remove(filepath.Dir(dir)) // the agents folder, if nothing else is in it
	if !did {
		return Skipped, "not installed", nil
	}
	return Removed, "plugin and marketplace " + Name, nil
}

// writeClaudeMarketplace lays out a marketplace whose one plugin is ./plugin,
// with an .mcp.json that runs this teslactl.
func (in *Installer) writeClaudeMarketplace(dir string) error {
	manifest, err := fs.ReadFile(in.Plugin, ".claude-plugin/plugin.json")
	if err != nil {
		return fmt.Errorf("reading the plugin manifest: %w", err)
	}
	var m map[string]any
	if err := json.Unmarshal(manifest, &m); err != nil {
		return fmt.Errorf("reading the plugin manifest: %w", err)
	}
	entry := map[string]any{"name": Name, "source": "./plugin"}
	for _, k := range []string{"description", "version", "author", "license", "keywords"} {
		if v, ok := m[k]; ok {
			entry[k] = v
		}
	}
	market := map[string]any{"name": Name, "plugins": []any{entry}}
	if author, ok := m["author"]; ok {
		market["owner"] = author
	}
	marketJSON, err := marshal(market)
	if err != nil {
		return err
	}
	mcp, err := in.mcpConfig(Name)
	if err != nil {
		return err
	}
	if err := writeFile(filepath.Join(dir, ".claude-plugin", "marketplace.json"), marketJSON); err != nil {
		return err
	}
	if err := writeFile(filepath.Join(dir, "plugin", ".claude-plugin", "plugin.json"), manifest); err != nil {
		return err
	}
	if err := writeFile(filepath.Join(dir, "plugin", ".mcp.json"), mcp); err != nil {
		return err
	}
	return copyTree(in.Plugin, "skills", filepath.Join(dir, "plugin", "skills"))
}

// claudeMarketplaces maps each registered marketplace's name to its folder.
func (in *Installer) claudeMarketplaces(ctx context.Context, claude string) (map[string]string, error) {
	out, err := in.Run(ctx, claude, "plugin", "marketplace", "list", "--json")
	if err != nil {
		return nil, err
	}
	var list []struct {
		Name            string `json:"name"`
		Path            string `json:"path"`
		InstallLocation string `json:"installLocation"`
	}
	if err := json.Unmarshal(bytes.TrimSpace(out), &list); err != nil {
		return nil, fmt.Errorf("reading `claude plugin marketplace list --json`: %w", err)
	}
	markets := make(map[string]string, len(list))
	for _, m := range list {
		markets[m.Name] = m.Path
		if m.Path == "" {
			markets[m.Name] = m.InstallLocation
		}
	}
	return markets, nil
}

func (in *Installer) claudePluginInstalled(ctx context.Context, claude string) (bool, error) {
	out, err := in.Run(ctx, claude, "plugin", "list", "--json")
	if err != nil {
		return false, err
	}
	var list []struct {
		ID    string `json:"id"`
		Scope string `json:"scope"`
	}
	if err := json.Unmarshal(bytes.TrimSpace(out), &list); err != nil {
		return false, fmt.Errorf("reading `claude plugin list --json`: %w", err)
	}
	for _, p := range list {
		if p.ID == Name+"@"+Name && (p.Scope == "" || p.Scope == "user") {
			return true, nil
		}
	}
	return false, nil
}

// ---- Antigravity ------------------------------------------------------------

func (in *Installer) antigravityDir() string {
	return filepath.Join(in.Home, ".gemini", "config", "plugins", Name)
}

func (in *Installer) installAntigravity() (Outcome, string, error) {
	_, lookErr := in.LookPath("agy")
	if lookErr != nil && !isDir(filepath.Join(in.Home, ".gemini")) {
		return Skipped, "agy is not on PATH and ~/.gemini does not exist", nil
	}
	dir := in.antigravityDir()
	if err := checkAntigravityOwned(dir); err != nil {
		return "", "", err
	}
	mcp, err := in.mcpConfig(AntigravityServer)
	if err != nil {
		return "", "", err
	}
	err = replaceDir(dir, func(tmp string) error {
		manifest, err := fs.ReadFile(in.Plugin, "plugin.json")
		if err != nil {
			return fmt.Errorf("reading the plugin manifest: %w", err)
		}
		if err := writeFile(filepath.Join(tmp, "plugin.json"), manifest); err != nil {
			return err
		}
		if err := writeFile(filepath.Join(tmp, "mcp_config.json"), mcp); err != nil {
			return err
		}
		return copyTree(in.Plugin, "skills", filepath.Join(tmp, "skills"))
	})
	if err != nil {
		return "", "", err
	}
	return Installed, "plugin folder " + dir, nil
}

func (in *Installer) uninstallAntigravity() (Outcome, string, error) {
	dir := in.antigravityDir()
	if _, err := os.Lstat(dir); errors.Is(err, os.ErrNotExist) {
		return Skipped, "not installed", nil
	}
	if err := checkAntigravityOwned(dir); err != nil {
		return "", "", err
	}
	if err := os.RemoveAll(dir); err != nil {
		return "", "", err
	}
	return Removed, "deleted " + dir, nil
}

// checkAntigravityOwned refuses a plugin folder that some other plugin owns,
// and a link: install never writes one, so it is someone's own setup, such as
// a link into a checkout.
func checkAntigravityOwned(dir string) error {
	info, err := os.Lstat(dir)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if info.Mode()&os.ModeSymlink != 0 {
		return fmt.Errorf("%s is a link, not a folder teslactl wrote, so it was left alone: remove the link and run this again", dir)
	}
	data, err := os.ReadFile(filepath.Join(dir, "plugin.json"))
	if err == nil {
		var m struct {
			Name string `json:"name"`
		}
		if json.Unmarshal(data, &m) == nil && m.Name == Name {
			return nil
		}
	}
	return fmt.Errorf("%s exists but is not this plugin, so it was left alone: move it away and run this again", dir)
}

// ---- OpenCode ---------------------------------------------------------------

func (in *Installer) openCodeDir() string {
	base := in.ConfigHome
	if base == "" {
		base = filepath.Join(in.Home, ".config")
	}
	return filepath.Join(base, "opencode")
}

func (in *Installer) openCodeSkillsDir() string { return filepath.Join(in.openCodeDir(), "skills") }

func (in *Installer) installOpenCode(ctx context.Context) (Outcome, string, error) {
	opencode, err := in.LookPath("opencode")
	if err != nil {
		return Skipped, "opencode is not on PATH", nil
	}
	if !filepath.IsAbs(in.Command) {
		return "", "", fmt.Errorf("the teslactl path must be absolute, got %q", in.Command)
	}
	skills, err := in.skillNames()
	if err != nil {
		return "", "", err
	}
	root := in.openCodeSkillsDir()
	// Check every folder before changing anything.
	for _, s := range skills {
		if err := checkSkillOwned(filepath.Join(root, s)); err != nil {
			return "", "", err
		}
	}
	// OpenCode's own command edits its config and keeps the comments in it.
	if _, err := in.Run(ctx, opencode, "mcp", "add", "--global", Name, "--", in.Command, "mcp"); err != nil {
		return "", "", err
	}
	for _, s := range skills {
		// Built whole, marker included, then swapped in: a failure part way
		// never leaves a folder a later run would not recognise.
		err := replaceDir(filepath.Join(root, s), func(tmp string) error {
			if err := copyTree(in.Plugin, path.Join("skills", s), tmp); err != nil {
				return err
			}
			return writeFile(filepath.Join(tmp, skillMarker), []byte(skillMarkerNote))
		})
		if err != nil {
			return "", "", err
		}
	}
	// Skills an earlier version installed that this one no longer ships.
	stale, err := staleSkills(root, skills)
	if err != nil {
		return "", "", err
	}
	for _, s := range stale {
		if err := os.RemoveAll(filepath.Join(root, s)); err != nil {
			return "", "", err
		}
	}
	detail := "MCP server " + Name + " and skills " + strings.Join(skills, ", ")
	if len(stale) > 0 {
		detail += "; removed old skills " + strings.Join(stale, ", ")
	}
	return Installed, detail, nil
}

func (in *Installer) uninstallOpenCode() (Outcome, string, error) {
	skills, err := in.skillNames()
	if err != nil {
		return "", "", err
	}
	root := in.openCodeSkillsDir()
	// Check every folder before changing anything, the config included.
	var remove []string
	for _, s := range skills {
		dst := filepath.Join(root, s)
		if _, err := os.Lstat(dst); errors.Is(err, os.ErrNotExist) {
			continue
		}
		if err := checkSkillOwned(dst); err != nil {
			return "", "", err
		}
		remove = append(remove, s)
	}
	stale, err := staleSkills(root, skills)
	if err != nil {
		return "", "", err
	}
	remove = append(remove, stale...)

	// Skills first: if one cannot be deleted, the config is still untouched
	// and a rerun finishes the job.
	var done []string
	for _, s := range remove {
		if err := os.RemoveAll(filepath.Join(root, s)); err != nil {
			return "", "", err
		}
		done = append(done, "skill "+s)
	}
	file, found, err := in.removeOpenCodeServer()
	if err != nil {
		return "", "", err
	}
	if found {
		done = append([]string{"MCP server in " + file}, done...)
	}
	if len(done) == 0 {
		return Skipped, "not installed", nil
	}
	return Removed, strings.Join(done, ", "), nil
}

// removeOpenCodeServer deletes the server entry from OpenCode's global config,
// keeping the rest of the file, comments included, as it was. A config that is
// a link (into a dotfiles repository, say) is edited where it points.
func (in *Installer) removeOpenCodeServer() (file string, found bool, err error) {
	for _, name := range []string{"opencode.jsonc", "opencode.json"} {
		file = filepath.Join(in.openCodeDir(), name)
		if _, err := os.Lstat(file); errors.Is(err, os.ErrNotExist) {
			continue
		}
		target, err := filepath.EvalSymlinks(file)
		if err != nil {
			return file, false, err
		}
		data, err := os.ReadFile(target)
		if err != nil {
			return file, false, err
		}
		text := string(data)
		removedAny := false
		for _, at := range [][]string{{"mcp", "servers", Name}, {"mcp", Name}} {
			out, removed, err := removeJSONCMember(text, at...)
			if err != nil {
				return file, false, fmt.Errorf("could not edit %s (%v): remove the %q entry under \"mcp\" by hand", file, err, Name)
			}
			if removed {
				text, removedAny = out, true
			}
		}
		if !removedAny {
			continue
		}
		info, err := os.Stat(target)
		if err != nil {
			return file, false, err
		}
		if err := writeFileMode(target, []byte(text), info.Mode().Perm()); err != nil {
			return file, false, err
		}
		return file, true, nil
	}
	return "", false, nil
}

// skillMarker is left in each skill folder install writes, so a later install
// or uninstall knows the folder is this plugin's.
const skillMarker = "." + Name

const skillMarkerNote = "Written by `teslactl install`; `teslactl uninstall` removes this folder.\n"

// checkSkillOwned refuses a skill folder that is not this plugin's: one with
// no marker, unless it is a link to the same skill inside a copy of this
// plugin (an older hand install): .../vitruvian-tesla-mcp/skills/<name> (an
// installed plugin folder) or .../vitruvian-tesla-mcp/plugin/skills/<name> (a
// repository checkout).
func checkSkillOwned(dir string) error {
	info, err := os.Lstat(dir)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if info.Mode()&os.ModeSymlink != 0 {
		if target, err := os.Readlink(dir); err == nil && linksToOurSkill(target, filepath.Base(dir)) {
			return nil
		}
	} else if _, err := os.Stat(filepath.Join(dir, skillMarker)); err == nil {
		return nil
	}
	return fmt.Errorf("%s exists but is not this plugin's skill, so it was left alone: move it away and run this again", dir)
}

func linksToOurSkill(target, skill string) bool {
	parts := strings.Split(filepath.ToSlash(filepath.Clean(target)), "/")
	n := len(parts)
	if n < 3 || parts[n-1] != skill || parts[n-2] != "skills" {
		return false
	}
	return parts[n-3] == Name || (n >= 4 && parts[n-3] == "plugin" && parts[n-4] == Name)
}

// staleSkills lists skill folders carrying this plugin's marker whose names are
// not in current: skills an earlier version shipped.
func staleSkills(root string, current []string) ([]string, error) {
	entries, err := os.ReadDir(root)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	keep := map[string]bool{}
	for _, s := range current {
		keep[s] = true
	}
	var stale []string
	for _, e := range entries {
		if keep[e.Name()] || !e.IsDir() { // e.IsDir is false for links
			continue
		}
		if _, err := os.Stat(filepath.Join(root, e.Name(), skillMarker)); err == nil {
			stale = append(stale, e.Name())
		}
	}
	return stale, nil
}

func (in *Installer) skillNames() ([]string, error) {
	entries, err := fs.ReadDir(in.Plugin, "skills")
	if err != nil {
		return nil, fmt.Errorf("reading the plugin's skills: %w", err)
	}
	var names []string
	for _, e := range entries {
		if e.IsDir() {
			names = append(names, e.Name())
		}
	}
	return names, nil
}

// ---- files ------------------------------------------------------------------

// replaceDir builds the new folder beside the old one and swaps it in, so an
// agent never reads a half-written plugin.
func replaceDir(dir string, build func(tmp string) error) error {
	parent := filepath.Dir(dir)
	if err := os.MkdirAll(parent, 0o755); err != nil {
		return err
	}
	tmp, err := os.MkdirTemp(parent, "."+filepath.Base(dir)+"-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	if err := os.Chmod(tmp, 0o755); err != nil {
		return err
	}
	if err := build(tmp); err != nil {
		return err
	}
	if err := os.RemoveAll(dir); err != nil {
		return err
	}
	return os.Rename(tmp, dir)
}

// copyTree copies root (a folder in fsys) to dst.
func copyTree(fsys fs.FS, root, dst string) error {
	return fs.WalkDir(fsys, root, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel := strings.TrimPrefix(strings.TrimPrefix(p, root), "/")
		target := filepath.Join(dst, filepath.FromSlash(rel))
		if d.IsDir() {
			return os.MkdirAll(target, 0o755)
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return err
		}
		return writeFile(target, data)
	})
}

func writeFile(name string, data []byte) error { return writeFileMode(name, data, 0o644) }

// writeFileMode writes through a temporary file and a rename, so a crash never
// leaves a truncated file behind.
func writeFileMode(name string, data []byte, mode os.FileMode) error {
	if err := os.MkdirAll(filepath.Dir(name), 0o755); err != nil {
		return err
	}
	f, err := os.CreateTemp(filepath.Dir(name), "."+filepath.Base(name)+"-")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	if _, err := f.Write(data); err != nil {
		f.Close()
		return err
	}
	if err := f.Chmod(mode); err != nil {
		f.Close()
		return err
	}
	if err := f.Close(); err != nil {
		return err
	}
	return os.Rename(f.Name(), name)
}

func marshal(v any) ([]byte, error) {
	data, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return nil, err
	}
	return append(data, '\n'), nil
}

func isDir(p string) bool {
	info, err := os.Stat(p)
	return err == nil && info.IsDir()
}

func samePath(a, b string) bool {
	clean := func(p string) string {
		if r, err := filepath.EvalSymlinks(p); err == nil {
			p = r
		}
		return filepath.Clean(p)
	}
	return clean(a) == clean(b)
}
