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

package tesla

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
)

// fakeFleet is a scripted Fleet API. Handlers are keyed by "METHOD /path".
type fakeFleet struct {
	t     *testing.T
	mu    sync.Mutex
	calls []string
	h     map[string]func(w http.ResponseWriter, r *http.Request)
}

func newFakeFleet(t *testing.T) (*fakeFleet, *Fleet) {
	f := &fakeFleet{t: t, h: map[string]func(http.ResponseWriter, *http.Request){}}
	srv := httptest.NewServer(f)
	t.Cleanup(srv.Close)
	return f, &Fleet{BaseURL: srv.URL, Token: func(context.Context) (string, error) { return "tok", nil }, PollInterval: 5 * time.Millisecond}
}

func (f *fakeFleet) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	key := r.Method + " " + r.URL.Path
	f.mu.Lock()
	f.calls = append(f.calls, key)
	h := f.h[key]
	f.mu.Unlock()
	if got := r.Header.Get("Authorization"); got != "Bearer tok" {
		f.t.Errorf("%s: Authorization = %q", key, got)
	}
	if h == nil {
		f.t.Errorf("unexpected call %s", key)
		w.WriteHeader(500)
		return
	}
	h(w, r)
}

func (f *fakeFleet) count(key string) int {
	f.mu.Lock()
	defer f.mu.Unlock()
	n := 0
	for _, c := range f.calls {
		if c == key {
			n++
		}
	}
	return n
}

func reply(body string) func(http.ResponseWriter, *http.Request) {
	return func(w http.ResponseWriter, _ *http.Request) { _, _ = w.Write([]byte(body)) }
}

func status(code int, body string) func(http.ResponseWriter, *http.Request) {
	return func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(code); _, _ = w.Write([]byte(body)) }
}

func TestVehicles(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles"] = reply(`{"response":[{"id":1,"vin":"7SAY","display_name":"Ludo","state":"asleep"}],"count":1}`)
	cars, err := fleet.Vehicles(context.Background())
	if err != nil || len(cars) != 1 || cars[0].VIN != "7SAY" || cars[0].State != "asleep" {
		t.Fatalf("got %+v, %v", cars, err)
	}
}

func TestVehicleDataAsksForLocationAndMaps408ToAsleep(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY/vehicle_data"] = func(w http.ResponseWriter, r *http.Request) {
		if ep := r.URL.Query().Get("endpoints"); !strings.Contains(ep, "location_data") || !strings.Contains(ep, "charge_state") {
			t.Errorf("endpoints = %q: location must be asked for by name", ep)
		}
		w.WriteHeader(http.StatusRequestTimeout)
	}
	if _, err := fleet.VehicleData(context.Background(), "7SAY"); !errors.Is(err, ErrAsleep) {
		t.Fatalf("err = %v, want ErrAsleep", err)
	}
}

func TestAPIErrorCarriesMessage(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY"] = status(403, `{"error":"unauthorized_missing_scopes","error_description":"vehicle_location"}`)
	_, err := fleet.Vehicle(context.Background(), "7SAY")
	var apiErr *APIError
	if !errors.As(err, &apiErr) || apiErr.Status != 403 || !strings.Contains(apiErr.Message, "missing_scopes") {
		t.Fatalf("err = %v", err)
	}
}

func TestWaitOnlineWakesOnceThenPolls(t *testing.T) {
	f, fleet := newFakeFleet(t)
	var mu sync.Mutex
	reads := 0
	f.h["GET /api/1/vehicles/7SAY"] = func(w http.ResponseWriter, _ *http.Request) {
		mu.Lock()
		reads++
		state := "asleep"
		if reads >= 4 {
			state = "online"
		}
		mu.Unlock()
		_ = json.NewEncoder(w).Encode(map[string]any{"response": map[string]string{"vin": "7SAY", "state": state}})
	}
	f.h["POST /api/1/vehicles/7SAY/wake_up"] = reply(`{"response":{"state":"asleep"}}`)
	if err := fleet.WaitOnline(context.Background(), "7SAY"); err != nil {
		t.Fatal(err)
	}
	// Tesla allows 3 wakes a minute and bills each one: polling must not
	// re-send wake_up every few seconds.
	if n := f.count("POST /api/1/vehicles/7SAY/wake_up"); n != 1 {
		t.Fatalf("sent %d wake_up calls, want 1", n)
	}
}

func TestWaitOnlineSkipsWakeWhenOnline(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY"] = reply(`{"response":{"state":"online"}}`)
	if err := fleet.WaitOnline(context.Background(), "7SAY"); err != nil {
		t.Fatal(err)
	}
	if n := f.count("POST /api/1/vehicles/7SAY/wake_up"); n != 0 {
		t.Fatalf("woke an online car %d times", n)
	}
}

func TestWaitOnlineGivesUpAtDeadline(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY"] = reply(`{"response":{"state":"asleep"}}`)
	f.h["POST /api/1/vehicles/7SAY/wake_up"] = reply(`{"response":{"state":"asleep"}}`)
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Millisecond)
	defer cancel()
	err := fleet.WaitOnline(ctx, "7SAY")
	if err == nil || !errors.Is(err, context.DeadlineExceeded) || !strings.Contains(err.Error(), "asleep") {
		t.Fatalf("err = %v", err)
	}
}

func TestCachedVehicleData(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY/vehicle_data_cached"] = reply(`{"response":{"charge_state":{"battery_level":64}}}`)
	d, err := fleet.CachedVehicleData(context.Background(), "7SAY")
	if err != nil || d.ChargeState == nil || d.ChargeState.BatteryLevel != 64 {
		t.Fatalf("got %+v, %v", d, err)
	}
	f.h["GET /api/1/vehicles/7SAY/vehicle_data_cached"] = status(404, `{}`)
	if _, err := fleet.CachedVehicleData(context.Background(), "7SAY"); !errors.Is(err, ErrNoCache) {
		t.Fatalf("404: err = %v, want ErrNoCache", err)
	}
	f.h["GET /api/1/vehicles/7SAY/vehicle_data_cached"] = status(412, `{}`)
	if _, err := fleet.CachedVehicleData(context.Background(), "7SAY"); !errors.Is(err, ErrNoCache) {
		t.Fatalf("412: err = %v, want ErrNoCache", err)
	}
}

func TestNavigateSendsShareBody(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["POST /api/1/vehicles/7SAY/command/navigation_request"] = func(w http.ResponseWriter, r *http.Request) {
		var body struct {
			Type        string            `json:"type"`
			Value       map[string]string `json:"value"`
			TimestampMS string            `json:"timestamp_ms"`
		}
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			t.Error(err)
		}
		if body.Type != "share_ext_content_raw" || body.Value["android.intent.extra.TEXT"] != "Ferry Building, SF" || body.TimestampMS != "1700000000000" {
			t.Errorf("body = %+v", body)
		}
		_, _ = w.Write([]byte(`{"response":{"result":true,"reason":""}}`))
	}
	if err := fleet.Navigate(context.Background(), "7SAY", "Ferry Building, SF", time.UnixMilli(1700000000000)); err != nil {
		t.Fatal(err)
	}
	f.h["POST /api/1/vehicles/7SAY/command/navigation_request"] = reply(`{"response":{"result":false,"reason":"bad_address"}}`)
	if err := fleet.Navigate(context.Background(), "7SAY", "x", time.Now()); err == nil || !strings.Contains(err.Error(), "bad_address") {
		t.Fatalf("refusal not surfaced: %v", err)
	}
}

func TestKeyPaired(t *testing.T) {
	f, fleet := newFakeFleet(t)
	for _, tc := range []struct {
		body          string
		paired, known bool
	}{
		{`{"response":{"key_paired_vins":["7SAY"],"unpaired_vins":[]}}`, true, true},
		{`{"response":{"key_paired_vins":[],"unpaired_vins":["7SAY"]}}`, false, true},
		{`{"response":{"vehicle_info":{}}}`, false, false},
	} {
		f.h["POST /api/1/vehicles/fleet_status"] = reply(tc.body)
		paired, known, err := fleet.KeyPaired(context.Background(), "7SAY")
		if err != nil || paired != tc.paired || known != tc.known {
			t.Errorf("%s: got paired=%v known=%v err=%v", tc.body, paired, known, err)
		}
	}
}

func TestRegisterPartner(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["POST /api/1/partner_accounts"] = func(w http.ResponseWriter, r *http.Request) {
		var body map[string]string
		_ = json.NewDecoder(r.Body).Decode(&body)
		if body["domain"] != "example.com" {
			t.Errorf("body = %v", body)
		}
		_, _ = w.Write([]byte(`{"response":{}}`))
	}
	if err := fleet.RegisterPartner(context.Background(), "example.com"); err != nil {
		t.Fatal(err)
	}
}

func TestWakeBudgetIsSharedAcrossCalls(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY"] = reply(`{"response":{"state":"asleep"}}`)
	f.h["POST /api/1/vehicles/7SAY/wake_up"] = reply(`{"response":{"state":"asleep"}}`)
	// Three commands in a row, each giving up quickly: without a shared
	// budget each would send its own wake.
	for i := 0; i < 3; i++ {
		ctx, cancel := context.WithTimeout(context.Background(), 20*time.Millisecond)
		_ = fleet.WaitOnline(ctx, "7SAY")
		cancel()
	}
	if n := f.count("POST /api/1/vehicles/7SAY/wake_up"); n != maxWakesPerMinute {
		t.Fatalf("sent %d wakes in under a minute, want %d", n, maxWakesPerMinute)
	}
}

func TestWakeBudgetRefillsAfterAMinute(t *testing.T) {
	now := time.Unix(1_700_000_000, 0)
	fleet := &Fleet{Now: func() time.Time { return now }}
	for i := 0; i < maxWakesPerMinute; i++ {
		if !mustTake(t, fleet, "V") {
			t.Fatalf("wake %d refused", i)
		}
	}
	if mustTake(t, fleet, "V") {
		t.Fatal("wake over budget allowed")
	}
	if !mustTake(t, fleet, "OTHER") {
		t.Fatal("budget should be per car")
	}
	now = now.Add(61 * time.Second)
	if !mustTake(t, fleet, "V") {
		t.Fatal("budget did not refill after a minute")
	}
}

func TestBaseURLFuncIsAskedEveryRequest(t *testing.T) {
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles"] = reply(`{"response":[]}`)
	base := fleet.BaseURL
	calls := 0
	fleet.BaseURL = "http://wrong.invalid"
	fleet.BaseURLFunc = func() (string, error) { calls++; return base, nil }
	for i := 0; i < 2; i++ {
		if _, err := fleet.Vehicles(context.Background()); err != nil {
			t.Fatal(err)
		}
	}
	if calls != 2 {
		t.Fatalf("BaseURLFunc called %d times", calls)
	}
	fleet.BaseURLFunc = func() (string, error) { return "", errors.New("not set up") }
	if _, err := fleet.Vehicles(context.Background()); err == nil || !strings.Contains(err.Error(), "not set up") {
		t.Fatalf("err = %v", err)
	}
}

func TestWakeBudgetIsSharedAcrossProcesses(t *testing.T) {
	// Two Fleets with one wake log stand in for two agents each running
	// their own `teslactl mcp`.
	log := filepath.Join(t.TempDir(), "wakes.json")
	a, b := &Fleet{WakeLog: log}, &Fleet{WakeLog: log}
	allowed := 0
	for i := 0; i < 3; i++ {
		for _, f := range []*Fleet{a, b} {
			if mustTake(t, f, "7SAY") {
				allowed++
			}
		}
	}
	if allowed != maxWakesPerMinute {
		t.Fatalf("two processes sent %d wakes in a minute, want %d in total", allowed, maxWakesPerMinute)
	}
	assertMode(t, log, 0o600)
}

func TestDamagedWakeLogIsAnEmptyBudget(t *testing.T) {
	log := filepath.Join(t.TempDir(), "wakes.json")
	if err := os.WriteFile(log, []byte("{garbage"), 0o600); err != nil {
		t.Fatal(err)
	}
	if !mustTake(t, &Fleet{WakeLog: log}, "7SAY") {
		t.Fatal("a damaged wake log blocked waking for good")
	}
}

func mustTake(t *testing.T, f *Fleet, vin string) bool {
	t.Helper()
	ok, err := f.takeWake(vin)
	if err != nil {
		t.Fatal(err)
	}
	return ok
}

func TestUnusableWakeLogFailsClosed(t *testing.T) {
	// The wake log's folder is a file, so it can be neither locked nor
	// written, even by root.
	blocker := filepath.Join(t.TempDir(), "not-a-dir")
	if err := os.WriteFile(blocker, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	f, fleet := newFakeFleet(t)
	f.h["GET /api/1/vehicles/7SAY"] = reply(`{"response":{"state":"asleep"}}`)
	f.h["POST /api/1/vehicles/7SAY/wake_up"] = reply(`{"response":{"state":"asleep"}}`)
	fleet.WakeLog = filepath.Join(blocker, "wakes.json")
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()
	err := fleet.WaitOnline(ctx, "7SAY")
	if err == nil || !strings.Contains(err.Error(), "wake budget") {
		t.Fatalf("err = %v", err)
	}
	if n := f.count("POST /api/1/vehicles/7SAY/wake_up"); n != 0 {
		t.Fatalf("woke the car %d times without being able to count it", n)
	}
}
