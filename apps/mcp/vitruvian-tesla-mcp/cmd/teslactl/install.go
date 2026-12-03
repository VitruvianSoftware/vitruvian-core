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
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	vitruviantesla "github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp"
	"github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/internal/agents"
	"github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/internal/tesla"
)

// runAgents is `teslactl install` and `teslactl uninstall`: it sets up (or
// removes) the plugin in every agent on this machine.
func runAgents(ctx context.Context, paths tesla.Paths, args []string, remove bool, out io.Writer) error {
	name := "install"
	if remove {
		name = "uninstall"
	}
	fs := flag.NewFlagSet(name, flag.ContinueOnError)
	only := fs.String("agents", "all", "comma-separated: claude-code, antigravity, opencode")
	command := new(string)
	if !remove {
		command = fs.String("command", "", "the teslactl the agents should run (default: this one)")
	}
	if err := fs.Parse(args); err != nil {
		return err
	}
	if fs.NArg() > 0 {
		return fmt.Errorf("%s takes no arguments (got %q)", name, strings.Join(fs.Args(), " "))
	}
	list, err := agents.ParseAgents(*only)
	if err != nil {
		return err
	}
	home, err := os.UserHomeDir()
	if err != nil {
		return fmt.Errorf("finding the home directory: %w", err)
	}
	if !filepath.IsAbs(paths.Dir) {
		return fmt.Errorf("teslactl's folder must be an absolute path, got %q (check TESLA_MCP_HOME)", paths.Dir)
	}
	in := &agents.Installer{
		Home:       home,
		ConfigHome: xdgConfigHome(os.Getenv),
		DataDir:    paths.Dir,
		Plugin:     vitruviantesla.Plugin(),
		Run:        agents.ExecRunner,
		LookPath:   exec.LookPath,
	}

	var results []agents.Result
	if remove {
		results = in.Uninstall(ctx, list)
	} else {
		if in.Command, err = installCommand(*command, os.Executable); err != nil {
			return err
		}
		fmt.Fprintf(out, "Setting up agents to run %s mcp\n\n", in.Command)
		results = in.Install(ctx, list)
	}
	return report(out, results, remove)
}

// xdgConfigHome is XDG_CONFIG_HOME, or "" for the default when it is unset or
// relative: the XDG spec says to ignore a relative value.
func xdgConfigHome(getenv func(string) string) string {
	if v := getenv("XDG_CONFIG_HOME"); filepath.IsAbs(v) {
		return v
	}
	return ""
}

func report(out io.Writer, results []agents.Result, remove bool) error {
	failed, changed := 0, 0
	for _, r := range results {
		fmt.Fprintf(out, "  %-12s %-10s %s\n", r.Agent.Title(), r.Outcome, r.Detail)
		switch r.Outcome {
		case agents.Failed:
			failed++
		case agents.Installed, agents.Removed:
			changed++
		}
	}
	if changed > 0 {
		fmt.Fprintln(out, "\nRestart open agent sessions to pick up the change.")
		if !remove {
			fmt.Fprintln(out, "Not set up with Tesla yet? Run `teslactl doctor` to see what is left.")
		}
	}
	if failed > 0 {
		return fmt.Errorf("%d of %d agents failed; see above", failed, len(results))
	}
	return nil
}

// installCommand picks the teslactl the agents will run: the one given, or the
// one running now. A copy inside a build folder or a temporary folder would
// vanish, so it is refused unless named on purpose.
func installCommand(explicit string, executable func() (string, error)) (string, error) {
	p := explicit
	if p == "" {
		var err error
		if p, err = executable(); err != nil {
			return "", fmt.Errorf("finding this program: %w (pass --command PATH)", err)
		}
	}
	abs, err := filepath.Abs(p)
	if err != nil {
		return "", err
	}
	info, err := os.Stat(abs)
	if err != nil {
		return "", err
	}
	if info.IsDir() || info.Mode()&0o111 == 0 {
		return "", fmt.Errorf("%s is not an executable file", abs)
	}
	if explicit == "" && looksTemporary(abs) {
		return "", errors.New("this teslactl is running from a build or temporary folder (" + abs +
			"), which agents cannot rely on: copy it somewhere permanent such as ~/.local/bin and run install from there, or pass --command PATH")
	}
	return abs, nil
}

// looksTemporary reports a path inside a Bazel output tree, Go's build cache
// or a `go run` folder, or a temporary folder that is cleared on reboot.
func looksTemporary(p string) bool {
	candidates := []string{filepath.Clean(p)}
	if r, err := filepath.EvalSymlinks(p); err == nil {
		candidates = append(candidates, r)
	}
	var tmps []string
	for _, t := range []string{os.TempDir(), "/tmp", "/private/tmp"} {
		tmps = append(tmps, filepath.Clean(t))
		if r, err := filepath.EvalSymlinks(t); err == nil {
			tmps = append(tmps, r)
		}
	}
	for _, c := range candidates {
		for _, elem := range strings.Split(filepath.ToSlash(c), "/") {
			if elem == "bazel-out" || elem == "execroot" || strings.HasPrefix(elem, "_bazel_") || isGoBuildDir(elem) {
				return true
			}
		}
		for _, t := range tmps {
			if strings.HasPrefix(c, t+string(filepath.Separator)) {
				return true
			}
		}
	}
	return false
}

// isGoBuildDir matches "go-build" (the build cache) and "go-build123456" (a
// `go run` work folder), not names that merely start with it.
func isGoBuildDir(elem string) bool {
	rest, ok := strings.CutPrefix(elem, "go-build")
	if !ok {
		return false
	}
	for _, r := range rest {
		if r < '0' || r > '9' {
			return false
		}
	}
	return true
}
