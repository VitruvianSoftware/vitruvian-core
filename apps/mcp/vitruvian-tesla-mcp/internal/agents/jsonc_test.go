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
	"reflect"
	"strings"
	"testing"
)

func TestRemoveJSONCMember(t *testing.T) {
	tests := []struct {
		name string
		doc  string
		path []string
		want string
	}{
		{
			name: "middle member with its comment lines",
			doc: `{
  "mcp": {
    "servers": {
      // About tesla.
      // Second line.
      "vitruvian-tesla-mcp": {
        "type": "local",
        "command": ["/x/teslactl", "mcp"]
      },
      "other": { "url": "http://a//b" }
    }
  }
}
`,
			path: []string{"mcp", "servers", "vitruvian-tesla-mcp"},
			want: `{
  "mcp": {
    "servers": {
      "other": { "url": "http://a//b" }
    }
  }
}
`,
		},
		{
			name: "last member drops the comma before it and keeps the previous line's comment",
			doc: `{
  "servers": {
    "a": 1, // about a
    // about x
    "x": [1, 2]
  }
}`,
			path: []string{"servers", "x"},
			want: `{
  "servers": {
    "a": 1 // about a
  }
}`,
		},
		{
			name: "only member",
			doc:  "{\n  \"mcp\": {\n    \"x\": true\n  }\n}",
			path: []string{"mcp", "x"},
			want: "{\n  \"mcp\": {\n  }\n}",
		},
		{
			name: "only member keeps the comment on the brace line and elsewhere",
			doc: `{
  "mcp": { // my servers
    // about x
    "x": true // x note
    // closing note
  }
}`,
			path: []string{"mcp", "x"},
			want: `{
  "mcp": { // my servers
    // closing note
  }
}`,
		},
		{
			name: "only member on one line",
			doc:  `{"x": 1}`,
			path: []string{"x"},
			want: `{}`,
		},
		{
			name: "last member's own trailing comment goes with it",
			doc:  "{\n  \"a\": 1,\n  \"x\": 2 // about x\n}",
			path: []string{"x"},
			want: "{\n  \"a\": 1\n}",
		},
		{
			name: "CRLF last member",
			doc:  "{\r\n  \"a\": 1,\r\n  // about x\r\n  \"x\": 2\r\n}\r\n",
			path: []string{"x"},
			want: "{\r\n  \"a\": 1\r\n}\r\n",
		},
		{
			name: "CRLF middle member",
			doc:  "{\r\n  \"x\": 2,\r\n  \"a\": 1\r\n}",
			path: []string{"x"},
			want: "{\r\n  \"a\": 1\r\n}",
		},
		{
			name: "trailing comma after the last member",
			doc:  "{\n  \"a\": 1,\n  \"x\": 2,\n}",
			path: []string{"x"},
			want: "{\n  \"a\": 1,\n}",
		},
		{
			name: "members on one line",
			doc:  `{"a": 1, "x": "}{//", "b": 2}`,
			path: []string{"x"},
			want: `{"a": 1, "b": 2}`,
		},
		{
			name: "block comments and escaped quotes are skipped",
			doc:  "{ /* \"x\": 0 */ \"k\\\"\": \"v\\\\\", \"x\": null }",
			path: []string{"x"},
			want: "{ /* \"x\": 0 */ \"k\\\"\": \"v\\\\\" }",
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, removed, err := removeJSONCMember(tt.doc, tt.path...)
			if err != nil {
				t.Fatal(err)
			}
			if !removed {
				t.Fatal("not removed")
			}
			if got != tt.want {
				t.Errorf("got:\n%s\nwant:\n%s", got, tt.want)
			}
		})
	}
}

func TestRemoveJSONCMemberMissing(t *testing.T) {
	doc := `{"mcp": {"servers": {"a": 1}}, "x": 2}`
	for _, path := range [][]string{{"mcp", "servers", "x"}, {"nope", "x"}, {"x", "y"}} {
		got, removed, err := removeJSONCMember(doc, path...)
		if err != nil || removed || got != doc {
			t.Errorf("%v: got %q, %v, %v; want unchanged", path, got, removed, err)
		}
	}
}

func TestRemoveJSONCMemberRefusesBadInput(t *testing.T) {
	for _, doc := range []string{
		`{"a": 1`,
		`{"a": "unterminated}`,
		`[1, 2]`,
		`{"a": 1} trailing`,
		`{"a": 1 /* open`,
		`{"x": 1, "x": 2}`,
	} {
		got, removed, err := removeJSONCMember(doc, "x")
		if err == nil || removed || got != doc {
			t.Errorf("%q: got %q, %v, %v; want an error and no change", doc, got, removed, err)
		}
	}
}

func TestRemoveJSONCMemberRealOpenCodeConfig(t *testing.T) {
	// Shaped like a real ~/.config/opencode/opencode.jsonc.
	doc := `{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    // A remote server, with a comment.
    "pagerduty": {
      "type": "remote",
      "url": "https://mcp.example.com/mcp",
      "headers": {
        "Authorization": "Token token={file:~/.config/x/api-key}"
      }
    },
    "servers": {
      // Vitruvian Tesla MCP: status and commands for the car.
      "vitruvian-tesla-mcp": {
        "type": "local",
        "command": ["/Users/me/.local/bin/teslactl", "mcp"]
      },
      "scrapling": {
        "type": "local",
        "command": ["/bin/scrapling", "mcp"]
      }
    }
  }
}
`
	got, removed, err := removeJSONCMember(doc, "mcp", "servers", "vitruvian-tesla-mcp")
	if err != nil || !removed {
		t.Fatalf("removed=%v err=%v", removed, err)
	}
	if strings.Contains(got, "teslactl") || strings.Contains(got, "Vitruvian Tesla") {
		t.Errorf("entry or its comment survived:\n%s", got)
	}
	for _, keep := range []string{"// A remote server, with a comment.", `"scrapling"`, `"pagerduty"`, "{file:~/.config/x/api-key}"} {
		if !strings.Contains(got, keep) {
			t.Errorf("lost %q:\n%s", keep, got)
		}
	}
	if want := strings.Replace(doc, `      // Vitruvian Tesla MCP: status and commands for the car.
      "vitruvian-tesla-mcp": {
        "type": "local",
        "command": ["/Users/me/.local/bin/teslactl", "mcp"]
      },
`, "", 1); got != want {
		t.Errorf("more than the entry changed:\n%s", got)
	}
}

func TestPutAndReadJSONCMember(t *testing.T) {
	entry := map[string]any{"command": "/usr/local/bin/teslactl", "args": []string{"mcp"}}

	// Empty document creates parent objects.
	doc, put, err := putJSONCMember("", []string{"mcpServers"}, "vitruvian-tesla-mcp", entry)
	if err != nil || put != jsoncAdded {
		t.Fatalf("empty doc: put=%v err=%v", put, err)
	}
	if ok, err := hasJSONCMember(doc, "mcpServers", "vitruvian-tesla-mcp"); err != nil || !ok {
		t.Fatalf("hasJSONCMember: ok=%v err=%v", ok, err)
	}
	gotVal, found, err := jsoncMemberValue(doc, "mcpServers", "vitruvian-tesla-mcp")
	if err != nil || !found {
		t.Fatalf("jsoncMemberValue: found=%v err=%v", found, err)
	}
	wantVal := map[string]any{"command": "/usr/local/bin/teslactl", "args": []any{"mcp"}}
	if !reflect.DeepEqual(gotVal, wantVal) {
		t.Fatalf("val = %#v, want %#v", gotVal, wantVal)
	}

	// Re-putting the same value is unchanged.
	doc2, put, err := putJSONCMember(doc, []string{"mcpServers"}, "vitruvian-tesla-mcp", entry)
	if err != nil || put != jsoncUnchanged || doc2 != doc {
		t.Fatalf("unchanged: put=%v err=%v", put, err)
	}

	// Comments and sibling entries survive add, replace, and remove.
	commented := `{
  // Keep this note.
  "mcpServers": {
    "other": { "command": "/bin/other" } // trailing note
  }
}
`
	added, put, err := putJSONCMember(commented, []string{"mcpServers"}, "vitruvian-tesla-mcp", entry)
	if err != nil || put != jsoncAdded {
		t.Fatalf("add to commented: put=%v err=%v", put, err)
	}
	if !strings.Contains(added, "// Keep this note.") || !strings.Contains(added, "// trailing note") {
		t.Fatalf("lost comments:\n%s", added)
	}

	updatedEntry := map[string]any{"command": "/opt/bin/teslactl", "args": []string{"mcp"}}
	replaced, put, err := putJSONCMember(added, []string{"mcpServers"}, "vitruvian-tesla-mcp", updatedEntry)
	if err != nil || put != jsoncReplaced || !strings.Contains(replaced, "/opt/bin/teslactl") {
		t.Fatalf("replace: put=%v err=%v\n%s", put, err, replaced)
	}
	removed, ok, err := removeJSONCMember(replaced, "mcpServers", "vitruvian-tesla-mcp")
	if err != nil || !ok {
		t.Fatalf("remove: ok=%v err=%v", ok, err)
	}
	if !strings.Contains(removed, "// Keep this note.") || strings.Contains(removed, "teslactl") {
		t.Fatalf("after remove:\n%s", removed)
	}
}
