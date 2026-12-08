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
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
)

func copyDir(t *testing.T, src, dst string) {
	t.Helper()
	if err := os.MkdirAll(dst, 0o755); err != nil {
		t.Fatal(err)
	}
	entries, err := os.ReadDir(src)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		s := filepath.Join(src, e.Name())
		d := filepath.Join(dst, e.Name())
		info, err := os.Stat(s)
		if err != nil {
			t.Fatal(err)
		}
		if info.IsDir() {
			copyDir(t, s, d)
			continue
		}
		in, err := os.Open(s)
		if err != nil {
			t.Fatal(err)
		}
		out, err := os.OpenFile(d, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, info.Mode())
		if err != nil {
			in.Close()
			t.Fatal(err)
		}
		if _, err := io.Copy(out, in); err != nil {
			in.Close()
			out.Close()
			t.Fatal(err)
		}
		in.Close()
		out.Close()
	}
}

func resolveRunfile(t *testing.T, rel string) string {
	t.Helper()
	if _, err := os.Stat(rel); err == nil {
		abs, err := filepath.Abs(rel)
		if err == nil {
			return abs
		}
		return rel
	}
	for _, env := range []string{"RUNFILES_DIR", "TEST_SRCDIR"} {
		if base := os.Getenv(env); base != "" {
			for _, candidate := range []string{
				filepath.Join(base, "_main", rel),
				filepath.Join(base, rel),
			} {
				if _, err := os.Stat(candidate); err == nil {
					return candidate
				}
			}
		}
	}
	t.Fatalf("runfile %q not found (cwd=%s)", rel, func() string { d, _ := os.Getwd(); return d }())
	return ""
}

func TestVitruvianSDKConformance(t *testing.T) {
	manifestEnv := os.Getenv("MANIFEST_PATH")
	conformanceEnv := os.Getenv("CONFORMANCE_BIN")
	if manifestEnv == "" || conformanceEnv == "" {
		t.Fatal("MANIFEST_PATH and CONFORMANCE_BIN must be set")
	}
	manifest := resolveRunfile(t, manifestEnv)
	conformanceBin := resolveRunfile(t, conformanceEnv)

	scratch := t.TempDir()
	folder := filepath.Join(scratch, "vitruvian-tesla")
	copyDir(t, filepath.Dir(manifest), folder)
	if err := os.Chmod(filepath.Join(folder, "bin", "tool"), 0o755); err != nil {
		t.Fatal(err)
	}

	home := filepath.Join(scratch, "home")
	teslaHome := filepath.Join(scratch, "tesla-mcp")
	if err := os.MkdirAll(home, 0o755); err != nil {
		t.Fatal(err)
	}
	env := append(os.Environ(),
		"HOME="+home,
		"TESLA_MCP_HOME="+teslaHome,
		"VITRUVIAN_TESLA_DRY_RUN=1",
	)

	conf := exec.Command(conformanceBin, folder)
	conf.Env = env
	if out, err := conf.CombinedOutput(); err != nil {
		t.Fatalf("conformance failed: %v\n%s", err, out)
	}
}
