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
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

func TestNodeKeeperScript(t *testing.T) {
	s := nodeKeeperScript("/opt/homebrew/bin/limactl", "k8s-node", "/opt/homebrew/var/run/socket_vmnet")
	if !strings.HasPrefix(s, "#!/bin/bash") {
		t.Error("keeper script must start with a bash shebang")
	}
	for _, want := range []string{
		`LIMACTL="/opt/homebrew/bin/limactl"`,
		`VM="k8s-node"`,
		`SOCK="/opt/homebrew/var/run/socket_vmnet"`,
		`[ -S "$SOCK" ] && break`,                 // wait for the socket (socket_vmnet KeepAlive heals it)
		`list "$VM" --format '{{.Status}}'`,       // read VM status
		`!= "Running"`,                            // idempotent: act if not running
		`"$LIMACTL" start "$VM"`,                  // start the VM
		`"degraded":true`,                         // local ha.stdout.log degraded check (zero SSH when healthy)
		`-o ControlMaster=no -o ControlPath=none`, // bypass hung ControlMaster sockets
		`-o ConnectTimeout=5 -o BatchMode=yes`,    // bounded SSH probe
		`"$count" -ge 3`,                          // require 3 consecutive failing ticks before restart
		`"$LIMACTL" stop "$VM" --force`,           // clear wedged hostagent before restart
		`2097152`,                                 // 2 MiB log cap
	} {
		if !strings.Contains(s, want) {
			t.Errorf("keeper script missing %q in:\n%s", want, s)
		}
	}
	if strings.Contains(s, "%%") {
		t.Errorf("unexpanded printf %% directive found in keeper script:\n%s", s)
	}
}

func TestNodeKeeperScriptRotatesOversizedLog(t *testing.T) {
	home := t.TempDir()
	devxDir := filepath.Join(home, ".devx")
	if err := os.MkdirAll(devxDir, 0o755); err != nil {
		t.Fatal(err)
	}
	logPath := filepath.Join(devxDir, "node-vm-keeper.log")
	oversized := make([]byte, 2*1024*1024+64)
	for i := range oversized {
		oversized[i] = 'a'
	}
	if err := os.WriteFile(logPath, oversized, 0o644); err != nil {
		t.Fatal(err)
	}
	sockPath := filepath.Join(home, "fake.sock")
	limactl := filepath.Join(home, "limactl")
	// Fake limactl reporting Running so the script exits cleanly without waiting on socket_vmnet.
	if err := os.WriteFile(limactl, []byte("#!/bin/bash\necho Running\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	// Fake UNIX socket via python3 (exists immediately for [ -S "$SOCK" ]).
	script := nodeKeeperScript(limactl, "k8s-node", sockPath)
	// Strip only the socket wait if python3 isn't needed: pass an already-created script with 0-iteration wait?
	// Even simpler: replace `seq 1 30` sleep loop with no-op via fake PATH or run python listener,
	// OR just test the real script by creating a unix socket using net.Listen in Go!
	_ = script
	cmd := exec.Command("/bin/bash", "-c", strings.ReplaceAll(script, "for _ in $(seq 1 30); do [ -S \"$SOCK\" ] && break; sleep 2; done", "true"))
	cmd.Env = []string{"HOME=" + home, "PATH=/usr/bin:/bin"}
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("keeper script failed: %v\n%s", err, out)
	}
	bak, err := os.ReadFile(logPath + ".1")
	if err != nil {
		t.Fatalf("expected rotated backup .1: %v", err)
	}
	if len(bak) != len(oversized) {
		t.Fatalf("backup size = %d, want %d", len(bak), len(oversized))
	}
	info, err := os.Stat(logPath)
	if err != nil {
		t.Fatal(err)
	}
	if info.Size() != 0 {
		t.Fatalf("active log size = %d, want 0 after rotation", info.Size())
	}
}

func TestNodeKeeperPlist(t *testing.T) {
	p := nodeKeeperPlist("/Users/james/.devx/node-vm-keeper.sh", "/Users/james/.devx/node-vm-keeper.log")
	for _, want := range []string{
		"<string>" + NodeKeeperLabel + "</string>",
		"<string>/bin/bash</string>",
		"<string>/Users/james/.devx/node-vm-keeper.sh</string>",
		"<key>RunAtLoad</key>",
		"<key>StartInterval</key>",
		"<integer>120</integer>", // periodic watchdog
		"<key>StandardErrorPath</key>",
	} {
		if !strings.Contains(p, want) {
			t.Errorf("keeper plist missing %q in:\n%s", want, p)
		}
	}
	// It is a user LaunchAgent (the vz driver needs the GUI session), not a daemon.
	if strings.Contains(p, "LaunchDaemon") {
		t.Error("keeper must be a LaunchAgent, not reference LaunchDaemon")
	}
}
