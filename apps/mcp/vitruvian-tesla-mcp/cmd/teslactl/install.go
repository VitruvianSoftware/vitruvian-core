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
	in := &agents.Installer{
		Home:       home,
		ConfigHome: os.Getenv("XDG_CONFIG_HOME"),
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

func looksTemporary(p string) bool {
	candidates := []string{p}
	if r, err := filepath.EvalSymlinks(p); err == nil {
		candidates = append(candidates, r)
	}
	tmp := filepath.Clean(os.TempDir())
	tmps := []string{tmp}
	if r, err := filepath.EvalSymlinks(tmp); err == nil {
		tmps = append(tmps, r)
	}
	for _, c := range candidates {
		slashed := filepath.ToSlash(c)
		for _, marker := range []string{"/bazel-out/", "/_bazel_", "/execroot/", "/go-build"} {
			if strings.Contains(slashed, marker) {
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
