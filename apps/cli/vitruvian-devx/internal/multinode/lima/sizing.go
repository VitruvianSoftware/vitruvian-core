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
	"fmt"
	"math"
	"strconv"
	"strings"

	"github.com/VitruvianSoftware/vitruvian-devx/internal/multinode/config"
)

const (
	// DefaultAutoDisk is applied when vm.auto is enabled without an explicit disk size.
	DefaultAutoDisk = "40GiB"
	// MinAutoMemoryGiB keeps auto-sized nodes safely above k3s + pod working-set OOM risk.
	MinAutoMemoryGiB = 4
	// MaxAutoMemoryGiB caps auto-sized VMs so high-RAM Macs retain host headroom.
	MaxAutoMemoryGiB = 16
	// MinAutoCPUs and MaxAutoCPUs bound proportional CPU allocation.
	MinAutoCPUs = 2
	MaxAutoCPUs = 4
	// HostMemoryWarningPercent is the non-fatal advisory threshold for Lima VM RAM.
	HostMemoryWarningPercent = 45
)

// ShellRunner is the minimal command-execution seam needed by ResolveVM and QueryHostHardware.
type ShellRunner interface {
	RunShell(ctx context.Context, command string) (string, error)
}

// RecommendVM computes host-RAM-proportional Lima VM sizing:
// memory = clamp(hostRAMGiB * 3 / 8, 4GiB, 16GiB), cpus = clamp(hostCPUs / 2, 2, 4),
// and disk defaulting to DefaultAutoDisk when empty.
func RecommendVM(hostRAMBytes uint64, hostCPUs int, disk string) config.VMConfig {
	const gib = 1024 * 1024 * 1024
	hostGiB := int(hostRAMBytes / gib)
	memGiB := (hostGiB * 3) / 8
	if memGiB < MinAutoMemoryGiB {
		memGiB = MinAutoMemoryGiB
	}
	if memGiB > MaxAutoMemoryGiB {
		memGiB = MaxAutoMemoryGiB
	}

	cpus := hostCPUs / 2
	if cpus < MinAutoCPUs {
		cpus = MinAutoCPUs
	}
	if cpus > MaxAutoCPUs {
		cpus = MaxAutoCPUs
	}

	if strings.TrimSpace(disk) == "" {
		disk = DefaultAutoDisk
	}

	return config.VMConfig{
		CPUs:   cpus,
		Memory: fmt.Sprintf("%dGiB", memGiB),
		Disk:   disk,
	}
}

// ParseMemoryBytes parses Lima/Kubernetes memory strings such as "6GiB", "512MiB",
// "10G", "16GB", or byte counts into bytes.
func ParseMemoryBytes(spec string) (uint64, bool) {
	s := strings.TrimSpace(spec)
	if s == "" {
		return 0, false
	}

	split := len(s)
	for i, r := range s {
		if (r < '0' || r > '9') && r != '.' {
			split = i
			break
		}
	}
	numStr := strings.TrimSpace(s[:split])
	unit := strings.ToLower(strings.TrimSpace(s[split:]))
	if numStr == "" {
		return 0, false
	}
	val, err := strconv.ParseFloat(numStr, 64)
	if err != nil || math.IsNaN(val) || math.IsInf(val, 0) || val <= 0 {
		return 0, false
	}

	var mult float64
	switch unit {
	case "", "b":
		mult = 1
	case "k", "ki", "kib":
		mult = 1024
	case "kb":
		mult = 1000
	case "m", "mi", "mib":
		mult = 1024 * 1024
	case "mb":
		mult = 1000 * 1000
	case "g", "gi", "gib":
		mult = 1024 * 1024 * 1024
	case "gb":
		mult = 1000 * 1000 * 1000
	case "t", "ti", "tib":
		mult = 1024 * 1024 * 1024 * 1024
	case "tb":
		mult = 1000 * 1000 * 1000 * 1000
	default:
		return 0, false
	}

	total := val * mult
	if math.IsInf(total, 0) || total > float64(math.MaxUint64) {
		return 0, false
	}
	return uint64(total), true
}

// CheckHostMemoryBudget returns a non-empty advisory warning and true when vmMemory
// exceeds HostMemoryWarningPercent of hostRAMBytes.
func CheckHostMemoryBudget(vmMemory string, hostRAMBytes uint64) (string, bool) {
	if hostRAMBytes == 0 {
		return "", false
	}
	vmBytes, ok := ParseMemoryBytes(vmMemory)
	if !ok {
		return "", false
	}
	pct := math.Round(float64(vmBytes) * 100.0 / float64(hostRAMBytes))
	if vmBytes*100 <= hostRAMBytes*HostMemoryWarningPercent {
		return "", false
	}
	hostGiB := hostRAMBytes / (1024 * 1024 * 1024)
	rec := RecommendVM(hostRAMBytes, 8, "")
	return fmt.Sprintf(
		"VM memory %s is %.0f%% of %dGiB host RAM (> %d%%); recommend <= %s (or vm.auto: true) to avoid macOS swap pressure",
		vmMemory, pct, hostGiB, HostMemoryWarningPercent, rec.Memory,
	), true
}

// QueryHostHardware reads physical memory (bytes) and logical CPU count on a macOS host.
func QueryHostHardware(ctx context.Context, runner ShellRunner) (uint64, int, error) {
	out, err := runner.RunShell(ctx, "sysctl -n hw.memsize && sysctl -n hw.ncpu")
	if err != nil {
		return 0, 0, fmt.Errorf("querying host hardware: %w", err)
	}
	lines := strings.Fields(out)
	if len(lines) < 2 {
		return 0, 0, fmt.Errorf("unexpected host hardware output: %q", strings.TrimSpace(out))
	}
	ramBytes, err := strconv.ParseUint(lines[0], 10, 64)
	if err != nil || ramBytes == 0 {
		return 0, 0, fmt.Errorf("invalid hw.memsize %q", lines[0])
	}
	cpus, err := strconv.Atoi(lines[1])
	if err != nil || cpus < 1 {
		return 0, 0, fmt.Errorf("invalid hw.ncpu %q", lines[1])
	}
	return ramBytes, cpus, nil
}

// ResolveVM resolves vm.auto / memory: "auto" (preserving any explicit partial overrides
// for cpus/memory/disk) using host hardware, and returns the resolved VMConfig plus
// best-effort host physical RAM in bytes.
func ResolveVM(ctx context.Context, runner ShellRunner, vm config.VMConfig) (config.VMConfig, uint64, error) {
	if !vm.IsAuto() {
		ramBytes, _, _ := QueryHostHardware(ctx, runner)
		return vm, ramBytes, nil
	}

	ramBytes, hostCPUs, err := QueryHostHardware(ctx, runner)
	if err != nil {
		return config.VMConfig{}, 0, fmt.Errorf("resolving auto VM sizing: %w", err)
	}
	resolved := RecommendVM(ramBytes, hostCPUs, vm.Disk)
	if vm.CPUs > 0 {
		resolved.CPUs = vm.CPUs
	}
	if mem := strings.TrimSpace(vm.Memory); mem != "" && !strings.EqualFold(mem, "auto") {
		resolved.Memory = mem
	}
	return resolved, ramBytes, nil
}
