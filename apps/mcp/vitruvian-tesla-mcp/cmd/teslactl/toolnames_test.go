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
	"encoding/json"
	"io/fs"
	"regexp"
	"testing"

	"github.com/modelcontextprotocol/go-sdk/mcp"

	vitruviantesla "github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp"
	"github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/internal/agents"
	"github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/internal/tesla"
)

// antigravityToolName is the rule Antigravity checks a tool's full name,
// mcp_<plugin>_<server>_<tool>, against; it drops any tool that fails it.
var antigravityToolName = regexp.MustCompile(`^[a-zA-Z0-9_-]{1,64}$`)

// Every tool the server offers must load in Antigravity, both from the shipped
// plugin folder and from the one `teslactl install` writes. The tool list
// comes from the server itself, so a new tool is checked without a test edit.
func TestToolNamesFitAntigravity(t *testing.T) {
	ctx := context.Background()
	ct, st := mcp.NewInMemoryTransports()
	ss, err := (&tesla.Server{}).MCP().Connect(ctx, st, nil)
	if err != nil {
		t.Fatal(err)
	}
	cs, err := mcp.NewClient(&mcp.Implementation{Name: "test"}, nil).Connect(ctx, ct, nil)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cs.Close(); _ = ss.Close() })
	res, err := cs.ListTools(ctx, nil)
	if err != nil {
		t.Fatal(err)
	}
	if len(res.Tools) == 0 {
		t.Fatal("the server lists no tools")
	}

	p := vitruviantesla.Plugin()
	var manifest struct {
		Name string `json:"name"`
	}
	var config struct {
		MCPServers map[string]json.RawMessage `json:"mcpServers"`
	}
	for file, v := range map[string]any{"plugin.json": &manifest, "mcp_config.json": &config} {
		data, err := fs.ReadFile(p, file)
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(data, v); err != nil {
			t.Fatalf("%s: %v", file, err)
		}
	}
	if manifest.Name != agents.Name {
		t.Errorf("plugin.json name %q, want %q", manifest.Name, agents.Name)
	}
	if len(config.MCPServers) != 1 || config.MCPServers[agents.AntigravityServer] == nil {
		t.Errorf("mcp_config.json servers %v, want just %q (the name install writes)", keys(config.MCPServers), agents.AntigravityServer)
	}

	for server := range config.MCPServers {
		for _, tool := range res.Tools {
			full := "mcp_" + manifest.Name + "_" + server + "_" + tool.Name
			if !antigravityToolName.MatchString(full) {
				t.Errorf("Antigravity would drop %s: %q is %d characters, the limit is 64", tool.Name, full, len(full))
			}
		}
	}
}

func keys(m map[string]json.RawMessage) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	return out
}
