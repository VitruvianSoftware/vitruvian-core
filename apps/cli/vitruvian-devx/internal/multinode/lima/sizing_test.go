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

package lima

import (
	"context"
	"errors"
	"strings"
	"testing"

	"github.com/VitruvianSoftware/vitruvian-devx/internal/multinode/config"
)

type fakeShellRunner struct {
	out string
	err error
}

func (f fakeShellRunner) RunShell(_ context.Context, _ string) (string, error) {
	return f.out, f.err
}

func TestRecommendVM(t *testing.T) {
	const gib = uint64(1024 * 1024 * 1024)
	cases := []struct {
		name     string
		ramGiB   uint64
		cpus     int
		disk     string
		wantCPUs int
		wantMem  string
		wantDisk string
	}{
		{"8G_4C_clamped_min", 8, 4, "", 2, "4GiB", DefaultAutoDisk},
		{"16G_10C_dfr", 16, 10, "", 4, "6GiB", DefaultAutoDisk},
		{"32G_8C_mbp", 32, 8, "60GiB", 4, "12GiB", "60GiB"},
		{"128G_16C_capped", 128, 16, "", 4, "16GiB", DefaultAutoDisk},
		{"unknown_cpus_clamped", 16, 1, "", 2, "6GiB", DefaultAutoDisk},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			got := RecommendVM(c.ramGiB*gib, c.cpus, c.disk)
			if got.CPUs != c.wantCPUs || got.Memory != c.wantMem || got.Disk != c.wantDisk {
				t.Errorf("got %+v, want cpus=%d memory=%s disk=%s", got, c.wantCPUs, c.wantMem, c.wantDisk)
			}
		})
	}
}

func TestParseMemoryBytes(t *testing.T) {
	const gib = uint64(1024 * 1024 * 1024)
	const mib = uint64(1024 * 1024)
	cases := []struct {
		in   string
		want uint64
		ok   bool
	}{
		{"6GiB", 6 * gib, true},
		{"10G", 10 * gib, true},
		{"512MiB", 512 * mib, true},
		{"256M", 256 * mib, true},
		{"1TiB", 1024 * gib, true},
		{"1024KiB", 1024 * 1024, true},
		{"16GB", 16_000_000_000, true},
		{"500MB", 500_000_000, true},
		{"", 0, false},
		{"auto", 0, false},
		{"-4GiB", 0, false},
		{"8XB", 0, false},
	}
	for _, c := range cases {
		got, ok := ParseMemoryBytes(c.in)
		if ok != c.ok || got != c.want {
			t.Errorf("ParseMemoryBytes(%q) = (%d, %v), want (%d, %v)", c.in, got, ok, c.want, c.ok)
		}
	}
}

func TestCheckHostMemoryBudget(t *testing.T) {
	const gib = uint64(1024 * 1024 * 1024)
	if msg, over := CheckHostMemoryBudget("6GiB", 16*gib); over || msg != "" {
		t.Errorf("6GiB on 16GiB (37.5%%) should not warn, got %q", msg)
	}
	if msg, over := CheckHostMemoryBudget("12GiB", 32*gib); over || msg != "" {
		t.Errorf("12GiB on 32GiB (37.5%%) should not warn, got %q", msg)
	}
	if msg, over := CheckHostMemoryBudget("10GiB", 16*gib); !over || !strings.Contains(msg, "6GiB") {
		t.Errorf("10GiB on 16GiB (62.5%%) should warn recommending 6GiB, got (%q, %v)", msg, over)
	}
	if msg, over := CheckHostMemoryBudget("20GiB", 32*gib); !over || !strings.Contains(msg, "12GiB") {
		t.Errorf("20GiB on 32GiB (62.5%%) should warn recommending 12GiB, got (%q, %v)", msg, over)
	}
}

func TestResolveVM(t *testing.T) {
	t.Run("auto with partial overrides", func(t *testing.T) {
		runner := fakeShellRunner{out: "17179869184\n10\n"} // 16GiB, 10 CPUs
		vm, ram, err := ResolveVM(context.Background(), runner, config.VMConfig{
			Auto: true,
			Disk: "80GiB",
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if ram != 17179869184 {
			t.Errorf("got ram=%d, want 17179869184", ram)
		}
		if vm.CPUs != 4 || vm.Memory != "6GiB" || vm.Disk != "80GiB" {
			t.Errorf("got %+v, want cpus=4 memory=6GiB disk=80GiB", vm)
		}
	})

	t.Run("memory auto respects explicit cpus", func(t *testing.T) {
		runner := fakeShellRunner{out: "34359738368\n8\n"} // 32GiB, 8 CPUs
		vm, _, err := ResolveVM(context.Background(), runner, config.VMConfig{
			CPUs:   3,
			Memory: "auto",
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if vm.CPUs != 3 || vm.Memory != "12GiB" || vm.Disk != DefaultAutoDisk {
			t.Errorf("got %+v, want cpus=3 memory=12GiB disk=%s", vm, DefaultAutoDisk)
		}
	})

	t.Run("auto fails loudly on sysctl error", func(t *testing.T) {
		runner := fakeShellRunner{err: errors.New("ssh down")}
		if _, _, err := ResolveVM(context.Background(), runner, config.VMConfig{Auto: true}); err == nil {
			t.Fatal("expected error when auto resolution cannot query host hardware")
		}
	})

	t.Run("static vm ignores sysctl failure", func(t *testing.T) {
		runner := fakeShellRunner{err: errors.New("ssh down")}
		in := config.VMConfig{CPUs: 4, Memory: "6GiB", Disk: "40GiB"}
		vm, ram, err := ResolveVM(context.Background(), runner, in)
		if err != nil || ram != 0 || vm != in {
			t.Errorf("got (%+v, %d, %v), want (%+v, 0, nil)", vm, ram, err, in)
		}
	})
}
