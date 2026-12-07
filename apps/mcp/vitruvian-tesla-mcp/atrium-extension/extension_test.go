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
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"

	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla"
)

type fakeFleet struct {
	vehicles   []tesla.Vehicle
	vehicle    tesla.Vehicle
	cachedData tesla.VehicleData
	cachedErr  error
	liveData   tesla.VehicleData
	woken      int
	navs       []string
}

func (f *fakeFleet) Vehicles(context.Context) ([]tesla.Vehicle, error) { return f.vehicles, nil }
func (f *fakeFleet) Vehicle(context.Context, string) (tesla.Vehicle, error) {
	return f.vehicle, nil
}

func (f *fakeFleet) VehicleData(context.Context, string) (tesla.VehicleData, error) {
	return f.liveData, nil
}

func (f *fakeFleet) CachedVehicleData(context.Context, string) (tesla.VehicleData, error) {
	return f.cachedData, f.cachedErr
}

func (f *fakeFleet) WaitOnline(context.Context, string) error {
	f.woken++
	return nil
}

func (f *fakeFleet) Navigate(_ context.Context, _, dest string, _ time.Time) error {
	f.navs = append(f.navs, dest)
	return nil
}

type fakeCar struct {
	tesla.Car
	calls []string
}

func (c *fakeCar) Lock(context.Context) error { c.calls = append(c.calls, "lock"); return nil }

func (c *fakeCar) Unlock(context.Context) error { c.calls = append(c.calls, "unlock"); return nil }

func (c *fakeCar) ClimateOn(context.Context) error {
	c.calls = append(c.calls, "climate_on")
	return nil
}

func (c *fakeCar) ClimateOff(context.Context) error {
	c.calls = append(c.calls, "climate_off")
	return nil
}

func (c *fakeCar) FlashLights(context.Context) error { c.calls = append(c.calls, "flash"); return nil }

func (c *fakeCar) HonkHorn(context.Context) error { c.calls = append(c.calls, "honk"); return nil }

func (c *fakeCar) OpenFrunk(context.Context) error {
	c.calls = append(c.calls, "open_frunk")
	return nil
}

func (c *fakeCar) ChargeStart(context.Context) error {
	c.calls = append(c.calls, "charge_start")
	return nil
}

func (c *fakeCar) ChargeStop(context.Context) error {
	c.calls = append(c.calls, "charge_stop")
	return nil
}

func (c *fakeCar) ChargePortOpen(context.Context) error {
	c.calls = append(c.calls, "charge_port_open")
	return nil
}

func (c *fakeCar) ChargePortClose(context.Context) error {
	c.calls = append(c.calls, "charge_port_close")
	return nil
}

func (c *fakeCar) OpenTrunk(context.Context) error {
	c.calls = append(c.calls, "open_trunk")
	return nil
}

func (c *fakeCar) CloseTrunk(context.Context) error {
	c.calls = append(c.calls, "close_trunk")
	return nil
}

func (c *fakeCar) VentWindows(context.Context) error {
	c.calls = append(c.calls, "vent_windows")
	return nil
}

func (c *fakeCar) CloseWindows(context.Context) error {
	c.calls = append(c.calls, "close_windows")
	return nil
}

func (c *fakeCar) SetSentryMode(_ context.Context, on bool) error {
	if on {
		c.calls = append(c.calls, "sentry_on")
	} else {
		c.calls = append(c.calls, "sentry_off")
	}
	return nil
}

func (c *fakeCar) ChangeClimateTemp(_ context.Context, d, _ float32) error {
	c.calls = append(c.calls, "temp")
	return nil
}

func (c *fakeCar) ChangeChargeLimit(_ context.Context, p int32) error {
	c.calls = append(c.calls, "limit")
	return nil
}

func (c *fakeCar) SetChargingAmps(_ context.Context, a int32) error {
	c.calls = append(c.calls, "amps")
	return nil
}

type fakeCommander struct {
	car *fakeCar
}

func (f *fakeCommander) Do(ctx context.Context, _ string, fn func(context.Context, tesla.Car) error) error {
	return fn(ctx, f.car)
}

func sampleVehicleData(state string) tesla.VehicleData {
	return tesla.VehicleData{
		VIN:         "5YJ3E1EA1NF000001",
		DisplayName: "Model Y",
		State:       state,
		ChargeState: &tesla.ChargeStateData{
			BatteryLevel:         78,
			BatteryRange:         234.5,
			ChargingState:        "Charging",
			ChargeLimitSOC:       80,
			ChargeCurrentRequest: 32,
		},
		ClimateState: &tesla.ClimateStateData{
			IsClimateOn:       false,
			DriverTempSetting: 21,
		},
		VehicleState: &tesla.VehicleStateData{
			Locked:     true,
			SentryMode: true,
		},
	}
}

type rpcHarness struct {
	t        *testing.T
	toTool   *io.PipeWriter
	fromTool *bufio.Reader
	storage  map[string]any
	clip     string
	statuses []map[string]any
	huds     []string
	done     chan int
}

func startHarness(t *testing.T, deps Deps, features []string) *rpcHarness {
	t.Helper()
	inR, inW := io.Pipe()
	outR, outW := io.Pipe()
	h := &rpcHarness{
		t:        t,
		toTool:   inW,
		fromTool: bufio.NewReader(outR),
		storage:  map[string]any{},
		done:     make(chan int, 1),
	}
	tool := NewToolWithIO(deps, inR, outW)
	go func() {
		h.done <- tool.Serve()
		_ = outW.Close()
	}()
	t.Cleanup(func() {
		_ = h.send(map[string]any{"jsonrpc": "2.0", "method": "shutdown"})
		_ = h.toTool.Close()
		<-h.done
	})

	featJSON, _ := json.Marshal(features)
	res := h.request(map[string]any{
		"jsonrpc": "2.0",
		"id":      1,
		"method":  "initialize",
		"params": map[string]any{
			"protocolVersions": []string{"2"},
			"language":         "en-US",
			"dataFolder":       t.TempDir(),
			"features":         json.RawMessage(featJSON),
		},
	})
	if res["error"] != nil {
		t.Fatalf("initialize error: %v", res["error"])
	}
	return h
}

func (h *rpcHarness) send(msg map[string]any) error {
	b, err := json.Marshal(msg)
	if err != nil {
		return err
	}
	_, err = h.toTool.Write(append(b, '\n'))
	return err
}

func (h *rpcHarness) request(msg map[string]any) map[string]any {
	h.t.Helper()
	if err := h.send(msg); err != nil {
		h.t.Fatal(err)
	}
	wantID := msg["id"]
	for {
		line, err := h.fromTool.ReadString('\n')
		if err != nil {
			h.t.Fatalf("read from tool: %v", err)
		}
		var m map[string]any
		if err := json.Unmarshal([]byte(line), &m); err != nil {
			h.t.Fatalf("bad json %q: %v", line, err)
		}
		if method, ok := m["method"].(string); ok {
			h.handleServerRequest(m, method)
			continue
		}
		if jsonIDEqual(m["id"], wantID) {
			return m
		}
	}
}

func jsonIDEqual(a, b any) bool {
	ab, _ := json.Marshal(a)
	bb, _ := json.Marshal(b)
	return string(ab) == string(bb)
}

func (h *rpcHarness) handleServerRequest(m map[string]any, method string) {
	id, hasID := m["id"]
	params, _ := m["params"].(map[string]any)
	switch method {
	case "storage/get":
		key, _ := params["key"].(string)
		if hasID {
			_ = h.send(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{"value": h.storage[key]}})
		}
	case "storage/set":
		key, _ := params["key"].(string)
		h.storage[key] = params["value"]
		if hasID {
			_ = h.send(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	case "clipboard/readText":
		var txt *string
		if h.clip != "" {
			txt = &h.clip
		}
		if hasID {
			_ = h.send(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{"text": txt}})
		}
	case "notify/hud":
		if msg, ok := params["message"].(string); ok {
			h.huds = append(h.huds, msg)
		}
		if hasID {
			_ = h.send(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	case "ui/status":
		h.statuses = append(h.statuses, params)
		if hasID {
			_ = h.send(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	default:
		if hasID {
			_ = h.send(map[string]any{"jsonrpc": "2.0", "id": id, "result": map[string]any{}})
		}
	}
}

func TestManifestVersionMatchesServerVersion(t *testing.T) {
	data, err := os.ReadFile("vitruvian-tool.json")
	if err != nil {
		t.Fatal(err)
	}
	var m struct {
		ID      string `json:"id"`
		Version string `json:"version"`
	}
	if err := json.Unmarshal(data, &m); err != nil {
		t.Fatal(err)
	}
	if m.ID != "dev.vitruvian.tesla" || m.Version != tesla.Version {
		t.Fatalf("manifest = %+v, want dev.vitruvian.tesla %s", m, tesla.Version)
	}
}

func TestCachedOpenDoesNotWakeAndCommandsWork(t *testing.T) {
	dir := t.TempDir()
	fleet := &fakeFleet{
		vehicle:    tesla.Vehicle{VIN: "5YJ3E1EA1NF000001", DisplayName: "Model Y", State: "asleep"},
		cachedData: sampleVehicleData("asleep"),
		liveData:   sampleVehicleData("online"),
	}
	car := &fakeCar{}
	deps := Deps{
		Fleet:      fleet,
		Commander:  &fakeCommander{car: car},
		Audit:      &tesla.Audit{Path: filepath.Join(dir, "audit.log")},
		DefaultVIN: func() string { return "5YJ3E1EA1NF000001" },
		Setup: func() tesla.SetupReport {
			return tesla.SetupReport{Configured: true, LoggedIn: true, KeyCreated: true, Domain: "example.com"}
		},
	}
	h := startHarness(t, deps, []string{toolkit.FeatureStatus, toolkit.FeatureStatusActivity, toolkit.FeatureChoice, toolkit.FeatureSections})

	// Opening the island panel reads cached data without waking the car.
	res := h.request(map[string]any{
		"jsonrpc": "2.0", "id": 2, "method": "ui/open", "params": map[string]any{"panel": "tesla"},
	})
	if res["error"] != nil {
		t.Fatalf("ui/open error: %v", res["error"])
	}
	if fleet.woken != 0 {
		t.Fatalf("opening panel woke a sleeping car %d times", fleet.woken)
	}
	if len(h.statuses) == 0 || h.statuses[len(h.statuses)-1]["activity"] != "78%" {
		t.Fatalf("expected 78%% closed-island status, got %v", h.statuses)
	}

	// Sensitive action requires confirmation: ask_open_frunk does NOT trigger frunk until confirm_sensitive.
	_ = h.request(map[string]any{
		"jsonrpc": "2.0", "id": 3, "method": "ui/event",
		"params": map[string]any{"panel": "tesla", "block": "ask_open_frunk", "event": "tap"},
	})
	if len(car.calls) != 0 {
		t.Fatalf("sensitive action ran before confirmation: %v", car.calls)
	}
	_ = h.request(map[string]any{
		"jsonrpc": "2.0", "id": 4, "method": "ui/event",
		"params": map[string]any{"panel": "tesla", "block": "confirm_sensitive", "event": "tap"},
	})
	if len(car.calls) != 1 || car.calls[0] != "open_frunk" {
		t.Fatalf("expected open_frunk after confirmation, got %v", car.calls)
	}

	// Clipboard navigation command reads clipboard and sends destination.
	h.clip = "San Francisco Airport"
	navRes := h.request(map[string]any{
		"jsonrpc": "2.0", "id": 5, "method": "command/run", "params": map[string]any{"command": "sendClipboardNav"},
	})
	if navRes["error"] != nil {
		t.Fatalf("sendClipboardNav failed: %v", navRes["error"])
	}
	if len(fleet.navs) != 1 || fleet.navs[0] != "San Francisco Airport" {
		t.Fatalf("navs = %v", fleet.navs)
	}
}

func TestLegacyHostAndUnconfiguredRefusal(t *testing.T) {
	fleet := &fakeFleet{cachedErr: errors.New("no cache")}
	deps := Deps{
		Fleet:     fleet,
		Commander: &fakeCommander{car: &fakeCar{}},
		Setup:     func() tesla.SetupReport { return tesla.SetupReport{NextSteps: []string{"Run teslactl setup"}} },
	}
	// Empty features list simulates pre-3.48 Atrium host.
	h := startHarness(t, deps, nil)

	openRes := h.request(map[string]any{
		"jsonrpc": "2.0", "id": 2, "method": "ui/open", "params": map[string]any{"panel": "tesla"},
	})
	raw, _ := json.Marshal(openRes["result"])
	if !strings.Contains(string(raw), "Tesla Setup Required") {
		t.Fatalf("expected setup view, got %s", raw)
	}
	settingsRes := h.request(map[string]any{
		"jsonrpc": "2.0", "id": 3, "method": "ui/open", "params": map[string]any{"panel": "settings"},
	})
	sraw, _ := json.Marshal(settingsRes["result"])
	if strings.Contains(string(sraw), `"type":"choice"`) || strings.Contains(string(sraw), `"section":true`) {
		t.Fatalf("legacy host received choice or section block: %s", sraw)
	}
	cmdRes := h.request(map[string]any{
		"jsonrpc": "2.0", "id": 4, "method": "command/run", "params": map[string]any{"command": "lockDoors"},
	})
	if cmdRes["error"] == nil {
		t.Fatal("expected unconfigured command refusal")
	}
}
