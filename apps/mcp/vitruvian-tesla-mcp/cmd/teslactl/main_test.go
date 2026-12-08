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
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/modelcontextprotocol/go-sdk/mcp"

	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla"
)

func hit(t *testing.T, h http.Handler, target string) *httptest.ResponseRecorder {
	t.Helper()
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, target, nil))
	return rec
}

func TestCallbackIgnoresAnythingWithoutTheLoginsState(t *testing.T) {
	codes, errs := make(chan string, 1), make(chan error, 1)
	h := callbackHandler("good-state", codes, errs)

	// Any local page can hit a localhost port; without the state it must not
	// be able to end the login, error or not.
	for _, target := range []string{
		"/callback?error=access_denied",
		"/callback?state=bad&error=access_denied",
		"/callback?state=bad&code=stolen",
	} {
		if rec := hit(t, h, target); rec.Code != http.StatusBadRequest {
			t.Errorf("%s: status %d", target, rec.Code)
		}
	}
	if len(codes) != 0 || len(errs) != 0 {
		t.Fatalf("a request without the state got through: codes=%d errs=%d", len(codes), len(errs))
	}
	if rec := hit(t, h, "/elsewhere"); rec.Code != http.StatusNotFound {
		t.Errorf("other paths: status %d", rec.Code)
	}
}

func TestCallbackDeliversCodeAndErrors(t *testing.T) {
	codes, errs := make(chan string, 1), make(chan error, 1)
	h := callbackHandler("s", codes, errs)
	if rec := hit(t, h, "/callback?state=s&code=the-code"); rec.Code != http.StatusOK {
		t.Fatalf("status %d", rec.Code)
	}
	if got := <-codes; got != "the-code" {
		t.Fatalf("code = %q", got)
	}

	rec := hit(t, h, "/callback?state=s&error=%3Cscript%3Ealert(1)%3C/script%3E")
	if ct := rec.Header().Get("Content-Type"); !strings.HasPrefix(ct, "text/plain") {
		t.Fatalf("error page is %q: a reflected error must not be rendered as HTML", ct)
	}
	if err := <-errs; !strings.Contains(err.Error(), "<script>") {
		t.Fatalf("error = %v", err)
	}
}

func TestCallbackExtraHitsDoNotBlock(t *testing.T) {
	codes, errs := make(chan string, 1), make(chan error, 1)
	h := callbackHandler("s", codes, errs)
	done := make(chan struct{})
	go func() {
		for i := 0; i < 3; i++ {
			hit(t, h, "/callback?state=s&code=c")
			hit(t, h, "/callback?state=s&error=e")
		}
		close(done)
	}()
	select {
	case <-done:
	case <-time.After(2 * time.Second):
		t.Fatal("a repeated callback blocked its handler")
	}
}

func connect(t *testing.T, srv *tesla.Server) *mcp.ClientSession {
	t.Helper()
	ctx := context.Background()
	ct, st := mcp.NewInMemoryTransports()
	ss, err := srv.MCP().Connect(ctx, st, nil)
	if err != nil {
		t.Fatal(err)
	}
	cs, err := mcp.NewClient(&mcp.Implementation{Name: "test"}, nil).Connect(ctx, ct, nil)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cs.Close(); _ = ss.Close() })
	return cs
}

func callText(t *testing.T, cs *mcp.ClientSession, name string) (bool, string) {
	t.Helper()
	res, err := cs.CallTool(context.Background(), &mcp.CallToolParams{Name: name, Arguments: map[string]any{}})
	if err != nil {
		t.Fatal(err)
	}
	var b strings.Builder
	for _, c := range res.Content {
		if tc, ok := c.(*mcp.TextContent); ok {
			b.WriteString(tc.Text)
		}
	}
	return res.IsError, b.String()
}

func TestServerPicksUpSetupWithoutRestart(t *testing.T) {
	paths := tesla.Paths{Dir: t.TempDir()}
	srv, err := newServer(paths)
	if err != nil {
		t.Fatal(err)
	}
	cs := connect(t, srv)
	if isErr, text := callText(t, cs, "list_vehicles"); !isErr || !strings.Contains(text, "not set up") {
		t.Fatalf("before setup: %v %q", isErr, text)
	}

	// The user runs `teslactl setup` while the server keeps running.
	if err := tesla.SaveConfig(paths, tesla.Config{ClientID: "id", Region: tesla.RegionNA, Domain: "example.com"}); err != nil {
		t.Fatal(err)
	}
	if isErr, text := callText(t, cs, "list_vehicles"); !isErr || !strings.Contains(text, "not logged in") {
		t.Fatalf("after setup the server should move on to the login step: %v %q", isErr, text)
	}
}

func TestServerStartsDespiteABrokenConfig(t *testing.T) {
	paths := tesla.Paths{Dir: t.TempDir()}
	if err := os.WriteFile(paths.Config(), []byte("{not json"), 0o600); err != nil {
		t.Fatal(err)
	}
	srv, err := newServer(paths)
	if err != nil {
		t.Fatalf("a broken config stopped the server, so get_setup_status could never explain it: %v", err)
	}
	cs := connect(t, srv)
	if isErr, text := callText(t, cs, "get_setup_status"); isErr || !strings.Contains(text, "config") {
		t.Fatalf("get_setup_status: %v %q", isErr, text)
	}
	if isErr, _ := callText(t, cs, "list_vehicles"); !isErr {
		t.Fatal("list_vehicles worked with a broken config")
	}
}

// The key is made before the Tesla app exists, hosted, and then setup must keep
// it: a replaced key would no longer match the hosted file or the car.
func TestKeygenBeforeSetupKeepsTheSameKey(t *testing.T) {
	paths := tesla.Paths{Dir: t.TempDir()}
	var out bytes.Buffer
	if err := runKeygen(paths, nil, &out); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(out.String(), "Created the command key") {
		t.Fatalf("first keygen: %q", out.String())
	}
	info, err := os.Stat(paths.PrivateKey())
	if err != nil {
		t.Fatal(err)
	}
	if mode := info.Mode().Perm(); mode != 0o600 {
		t.Fatalf("private key mode %o, want 600", mode)
	}
	hosted, err := os.ReadFile(paths.PublicKey())
	if err != nil {
		t.Fatal(err)
	}

	out.Reset()
	if err := runKeygen(paths, nil, &out); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(out.String(), "Kept the existing command key") {
		t.Fatalf("second keygen: %q", out.String())
	}
	if err := runSetup(paths, []string{"--client-id", "id", "--domain", "example.com"}); err != nil {
		t.Fatal(err)
	}
	after, err := os.ReadFile(paths.PublicKey())
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(hosted, after) {
		t.Fatal("setup after keygen replaced the key, so the hosted copy no longer matches")
	}
}

func TestKeygenRejectsArguments(t *testing.T) {
	paths := tesla.Paths{Dir: t.TempDir()}
	var out bytes.Buffer
	err := runKeygen(paths, []string{"--domain", "example.com"}, &out)
	if err == nil || !strings.Contains(err.Error(), "no arguments") {
		t.Fatalf("keygen with arguments: %v", err)
	}
	if _, statErr := os.Stat(paths.PrivateKey()); !os.IsNotExist(statErr) {
		t.Fatal("keygen made a key despite refusing its arguments")
	}
}

func TestRunCall(t *testing.T) {
	paths := tesla.Paths{Dir: t.TempDir()}
	var out bytes.Buffer
	if err := runCall(context.Background(), paths, []string{"get_setup_status"}, &out); err != nil {
		t.Fatalf("get_setup_status: %v", err)
	}
	var report tesla.SetupReport
	if err := json.Unmarshal(out.Bytes(), &report); err != nil {
		t.Fatalf("invalid JSON %q: %v", out.String(), err)
	}
	if report.ConfigDir != paths.Dir || report.Configured {
		t.Fatalf("unexpected report: %+v", report)
	}

	out.Reset()
	if err := runCall(context.Background(), paths, []string{"get_setup_status", "{}"}, &out); err != nil {
		t.Fatalf("get_setup_status with empty json: %v", err)
	}

	for _, bad := range [][]string{
		nil,
		{"get_setup_status", "{not-json"},
		{"get_setup_status", "[]"},
		{"get_setup_status", "{}", "extra"},
		{"no_such_tool", "{}"},
	} {
		out.Reset()
		if err := runCall(context.Background(), paths, bad, &out); err == nil {
			t.Errorf("runCall(%v): expected error", bad)
		}
	}
}
