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
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

// stubFleet records calls and answers from fields.
type stubFleet struct {
	mu        sync.Mutex
	cars      []Vehicle
	state     string
	data      VehicleData
	cached    VehicleData
	cachedErr error
	waitErr   error
	waits     int
	dataReads int
	navigated []string
}

func (f *stubFleet) Vehicles(context.Context) ([]Vehicle, error) { return f.cars, nil }
func (f *stubFleet) Vehicle(_ context.Context, vin string) (Vehicle, error) {
	return Vehicle{VIN: vin, DisplayName: "Ludo", State: f.state}, nil
}

func (f *stubFleet) VehicleData(context.Context, string) (VehicleData, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.dataReads++
	return f.data, nil
}

func (f *stubFleet) CachedVehicleData(context.Context, string) (VehicleData, error) {
	return f.cached, f.cachedErr
}

func (f *stubFleet) WaitOnline(context.Context, string) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.waits++
	if f.waitErr == nil {
		f.state = "online"
	}
	return f.waitErr
}

func (f *stubFleet) Navigate(_ context.Context, vin, dest string, _ time.Time) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.navigated = append(f.navigated, vin+":"+dest)
	return nil
}

// fakeCar records which methods ran.
type fakeCar struct {
	mu    sync.Mutex
	calls []string
	err   error
}

func (c *fakeCar) rec(s string) error {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.calls = append(c.calls, s)
	return c.err
}

func (c *fakeCar) Lock(context.Context) error            { return c.rec("Lock") }
func (c *fakeCar) Unlock(context.Context) error          { return c.rec("Unlock") }
func (c *fakeCar) ClimateOn(context.Context) error       { return c.rec("ClimateOn") }
func (c *fakeCar) ClimateOff(context.Context) error      { return c.rec("ClimateOff") }
func (c *fakeCar) ChargeStart(context.Context) error     { return c.rec("ChargeStart") }
func (c *fakeCar) ChargeStop(context.Context) error      { return c.rec("ChargeStop") }
func (c *fakeCar) ChargePortOpen(context.Context) error  { return c.rec("ChargePortOpen") }
func (c *fakeCar) ChargePortClose(context.Context) error { return c.rec("ChargePortClose") }
func (c *fakeCar) HonkHorn(context.Context) error        { return c.rec("HonkHorn") }
func (c *fakeCar) FlashLights(context.Context) error     { return c.rec("FlashLights") }
func (c *fakeCar) OpenTrunk(context.Context) error       { return c.rec("OpenTrunk") }
func (c *fakeCar) CloseTrunk(context.Context) error      { return c.rec("CloseTrunk") }
func (c *fakeCar) OpenFrunk(context.Context) error       { return c.rec("OpenFrunk") }
func (c *fakeCar) VentWindows(context.Context) error     { return c.rec("VentWindows") }
func (c *fakeCar) CloseWindows(context.Context) error    { return c.rec("CloseWindows") }
func (c *fakeCar) ChangeClimateTemp(_ context.Context, d, p float32) error {
	return c.rec("ChangeClimateTemp(" + ftoa(d) + "," + ftoa(p) + ")")
}

func (c *fakeCar) ChangeChargeLimit(_ context.Context, p int32) error {
	return c.rec("ChangeChargeLimit(" + itoa(int(p)) + ")")
}

func (c *fakeCar) SetChargingAmps(_ context.Context, a int32) error {
	return c.rec("SetChargingAmps(" + itoa(int(a)) + ")")
}

func (c *fakeCar) SetSentryMode(_ context.Context, on bool) error {
	if on {
		return c.rec("SetSentryMode(true)")
	}
	return c.rec("SetSentryMode(false)")
}

func ftoa(f float32) string { b, _ := json.Marshal(f); return string(b) }
func itoa(i int) string     { b, _ := json.Marshal(i); return string(b) }

type fakeCommander struct {
	car  *fakeCar
	vins []string
}

func (c *fakeCommander) Do(ctx context.Context, vin string, fn func(context.Context, Car) error) error {
	c.vins = append(c.vins, vin)
	return fn(ctx, c.car)
}

type harness struct {
	srv    *Server
	fleet  *stubFleet
	car    *fakeCar
	cmd    *fakeCommander
	audit  string
	client *mcp.ClientSession
}

func newHarness(t *testing.T, fleet *stubFleet, defaultVIN string) *harness {
	t.Helper()
	car := &fakeCar{}
	h := &harness{fleet: fleet, car: car, cmd: &fakeCommander{car: car}, audit: filepath.Join(t.TempDir(), "audit.log")}
	srv := &Server{
		Fleet: fleet, Commander: h.cmd, Audit: &Audit{Path: h.audit}, DefaultVIN: defaultVIN,
		Setup: func() SetupReport { return SetupReport{Configured: true} },
	}
	h.srv = srv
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
	h.client = cs
	return h
}

func (h *harness) call(t *testing.T, name string, args map[string]any) (*mcp.CallToolResult, string) {
	t.Helper()
	res, err := h.client.CallTool(context.Background(), &mcp.CallToolParams{Name: name, Arguments: args})
	if err != nil {
		t.Fatalf("%s: %v", name, err)
	}
	var text strings.Builder
	for _, c := range res.Content {
		if tc, ok := c.(*mcp.TextContent); ok {
			text.WriteString(tc.Text)
		}
	}
	return res, text.String()
}

func (h *harness) auditLines(t *testing.T) []AuditEntry {
	t.Helper()
	f, err := os.Open(h.audit)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = f.Close() }()
	var out []AuditEntry
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		var e AuditEntry
		if err := json.Unmarshal(sc.Bytes(), &e); err != nil {
			t.Fatal(err)
		}
		out = append(out, e)
	}
	return out
}

func TestToolsAndSafetyHints(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	res, err := h.client.ListTools(context.Background(), nil)
	if err != nil {
		t.Fatal(err)
	}
	got := map[string]*mcp.Tool{}
	var names []string
	for _, tool := range res.Tools {
		got[tool.Name] = tool
		names = append(names, tool.Name)
	}
	sort.Strings(names)
	want := []string{
		"close_charge_port", "close_trunk", "close_windows", "flash_lights", "get_setup_status", "get_vehicle_status",
		"honk_horn", "list_vehicles", "lock_doors", "open_charge_port", "open_frunk", "open_trunk", "send_navigation",
		"set_cabin_temperature", "set_charge_limit", "set_charging_amps", "set_sentry_mode", "start_charging",
		"start_climate", "stop_charging", "stop_climate", "unlock_doors", "vent_windows",
	}
	if strings.Join(names, ",") != strings.Join(want, ",") {
		t.Fatalf("tools:\n got %v\nwant %v", names, want)
	}
	for _, n := range []string{"get_setup_status", "list_vehicles", "get_vehicle_status"} {
		if !got[n].Annotations.ReadOnlyHint {
			t.Errorf("%s should be read-only", n)
		}
	}
	// The ones that make the car easier to get into must carry the
	// destructive hint so clients ask first.
	sensitive := map[string]bool{"unlock_doors": true, "open_trunk": true, "open_frunk": true, "vent_windows": true, "open_charge_port": true, "set_sentry_mode": true}
	for n, tool := range got {
		a := tool.Annotations
		if a.ReadOnlyHint {
			continue
		}
		if d := a.DestructiveHint != nil && *a.DestructiveHint; d != sensitive[n] {
			t.Errorf("%s destructive=%v, want %v", n, d, sensitive[n])
		}
	}
}

func TestStatusOfSleepingCarUsesCacheAndDoesNotWake(t *testing.T) {
	lat, lon := 34.1, -118.1
	fleet := &stubFleet{state: "asleep"}
	fleet.cached.ChargeState = &ChargeStateData{BatteryLevel: 71, ChargeLimitSOC: 80}
	fleet.cached.DriveState = &DriveStateData{Latitude: &lat, Longitude: &lon}
	h := newHarness(t, fleet, "7SAY")

	res, text := h.call(t, "get_vehicle_status", nil)
	if res.IsError {
		t.Fatalf("error: %s", text)
	}
	if fleet.waits != 0 || fleet.dataReads != 0 {
		t.Fatalf("woke the car (waits=%d, live reads=%d) without wake=true", fleet.waits, fleet.dataReads)
	}
	var st Status
	if err := json.Unmarshal([]byte(text), &st); err != nil {
		t.Fatal(err)
	}
	if st.State != "asleep" || st.Battery == nil || st.Battery.LevelPercent != 71 || st.Location != nil || !strings.Contains(st.Note, "wake=true") {
		t.Fatalf("status = %+v", st)
	}

	fleet.cachedErr = ErrNoCache
	_, text = h.call(t, "get_vehicle_status", nil)
	if !strings.Contains(text, "no recent cached data") {
		t.Fatalf("no-cache note missing: %s", text)
	}
}

func TestStatusWithWakeReadsLiveData(t *testing.T) {
	fleet := &stubFleet{state: "asleep", data: VehicleData{VIN: "7SAY", State: "online"}}
	h := newHarness(t, fleet, "7SAY")
	res, text := h.call(t, "get_vehicle_status", map[string]any{"wake": true})
	if res.IsError || fleet.waits != 1 || fleet.dataReads != 1 {
		t.Fatalf("waits=%d reads=%d err=%v %s", fleet.waits, fleet.dataReads, res.IsError, text)
	}
}

func TestCommandWakesSignsAndAudits(t *testing.T) {
	fleet := &stubFleet{state: "asleep"}
	h := newHarness(t, fleet, "7SAY")
	res, text := h.call(t, "lock_doors", nil)
	if res.IsError {
		t.Fatalf("lock failed: %s", text)
	}
	if fleet.waits != 1 || strings.Join(h.car.calls, ",") != "Lock" || h.cmd.vins[0] != "7SAY" {
		t.Fatalf("waits=%d calls=%v vins=%v", fleet.waits, h.car.calls, h.cmd.vins)
	}
	lines := h.auditLines(t)
	if len(lines) != 2 || lines[0].Phase != "requested" || lines[1].Phase != "result" ||
		lines[1].Tool != "lock_doors" || !lines[1].OK || lines[1].VIN != "7SAY" {
		t.Fatalf("audit = %+v", lines)
	}
	assertMode(t, h.audit, 0o600)
}

func TestFailedCommandIsAuditedAndReported(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	h.car.err = ErrKeyNotPaired
	res, text := h.call(t, "unlock_doors", nil)
	if !res.IsError || !strings.Contains(text, "pairing link") {
		t.Fatalf("want a pairing error, got IsError=%v %q", res.IsError, text)
	}
	lines := h.auditLines(t)
	if len(lines) != 2 || lines[1].OK || !strings.Contains(lines[1].Error, "pairing") {
		t.Fatalf("audit = %+v", lines)
	}
}

func TestWakeFailureStopsTheCommand(t *testing.T) {
	fleet := &stubFleet{state: "asleep", waitErr: errors.New("the car did not wake up in time")}
	h := newHarness(t, fleet, "7SAY")
	res, _ := h.call(t, "honk_horn", nil)
	if !res.IsError || len(h.car.calls) != 0 {
		t.Fatalf("IsError=%v calls=%v", res.IsError, h.car.calls)
	}
}

func TestParameterisedCommands(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	for _, tc := range []struct {
		tool string
		args map[string]any
		want string
	}{
		{"set_cabin_temperature", map[string]any{"temperature": 70}, "ChangeClimateTemp(21,21)"},
		{"set_cabin_temperature", map[string]any{"temperature": 22.4, "unit": "C"}, "ChangeClimateTemp(22.5,22.5)"},
		{"set_charge_limit", map[string]any{"percent": 80}, "ChangeChargeLimit(80)"},
		{"set_charging_amps", map[string]any{"amps": 16}, "SetChargingAmps(16)"},
		{"set_sentry_mode", map[string]any{"enabled": true}, "SetSentryMode(true)"},
		{"set_sentry_mode", map[string]any{"enabled": false}, "SetSentryMode(false)"},
	} {
		h.car.calls = nil
		res, text := h.call(t, tc.tool, tc.args)
		if res.IsError || len(h.car.calls) != 1 || h.car.calls[0] != tc.want {
			t.Errorf("%s %v: calls=%v err=%v %s", tc.tool, tc.args, h.car.calls, res.IsError, text)
		}
	}
}

func TestOutOfRangeValuesNeverReachTheCar(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	for _, tc := range []struct {
		tool string
		args map[string]any
	}{
		{"set_cabin_temperature", map[string]any{"temperature": 95}},
		{"set_cabin_temperature", map[string]any{"temperature": 20, "unit": "K"}},
		{"set_charge_limit", map[string]any{"percent": 40}},
		{"set_charge_limit", map[string]any{"percent": 101}},
		{"set_charging_amps", map[string]any{"amps": 0}},
		{"send_navigation", map[string]any{"destination": "  "}},
		{"send_navigation", map[string]any{"destination": strings.Repeat("x", maxDestination+1)}},
		{"flash_lights", map[string]any{"vin": "not-a-vin"}},
		{"flash_lights", map[string]any{"vin": "5YJ3E1EA7KF00000O"}}, // O is never in a VIN
	} {
		res, _ := h.call(t, tc.tool, tc.args)
		if !res.IsError {
			t.Errorf("%s %v was accepted", tc.tool, tc.args)
		}
	}
	if len(h.car.calls) != 0 || len(h.fleet.navigated) != 0 {
		t.Fatalf("rejected values reached the car: %v %v", h.car.calls, h.fleet.navigated)
	}
}

func TestNavigation(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	res, text := h.call(t, "send_navigation", map[string]any{"destination": "Griffith Observatory"})
	if res.IsError || len(h.fleet.navigated) != 1 || h.fleet.navigated[0] != "7SAY:Griffith Observatory" {
		t.Fatalf("navigated=%v %s", h.fleet.navigated, text)
	}
	if lines := h.auditLines(t); len(lines) != 2 || lines[1].Tool != "send_navigation" || !lines[1].OK {
		t.Fatalf("audit = %+v", lines)
	}
}

func TestVINResolution(t *testing.T) {
	const only, other = "5YJ3E1EA7KF000001", "7SAYGDEE0NF000002"
	one := &stubFleet{state: "online", cars: []Vehicle{{VIN: only}}}
	h := newHarness(t, one, "")
	if res, text := h.call(t, "flash_lights", nil); res.IsError || h.cmd.vins[0] != only {
		t.Fatalf("single car not picked: %v %s", h.cmd.vins, text)
	}
	if res, _ := h.call(t, "flash_lights", map[string]any{"vin": strings.ToLower(other)}); res.IsError || h.cmd.vins[1] != other {
		t.Fatalf("explicit vin not used (upper-cased): %v", h.cmd.vins)
	}

	two := &stubFleet{state: "online", cars: []Vehicle{{VIN: only, DisplayName: "One"}, {VIN: other, DisplayName: "Two"}}}
	h2 := newHarness(t, two, "")
	res, text := h2.call(t, "flash_lights", nil)
	if !res.IsError || !strings.Contains(text, only) || !strings.Contains(text, other) {
		t.Fatalf("ambiguous account should list both cars: %s", text)
	}
}

func TestCommandIsRefusedWhenTheAuditLogCannotBeWritten(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	// A directory where the log file should be: unwritable even for root.
	h.srv.Audit = &Audit{Path: t.TempDir()}
	res, text := h.call(t, "unlock_doors", nil)
	if !res.IsError || !strings.Contains(text, "audit log") {
		t.Fatalf("IsError=%v %q", res.IsError, text)
	}
	if len(h.car.calls) != 0 {
		t.Fatalf("a command went out with no audit record: %v", h.car.calls)
	}
}

func TestRepeatingCommandsAreNotIdempotent(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "7SAY")
	res, err := h.client.ListTools(context.Background(), nil)
	if err != nil {
		t.Fatal(err)
	}
	for _, tool := range res.Tools {
		want := !repeating[tool.Name]
		if tool.Annotations.ReadOnlyHint {
			continue
		}
		if tool.Annotations.IdempotentHint != want {
			t.Errorf("%s idempotent=%v, want %v", tool.Name, tool.Annotations.IdempotentHint, want)
		}
	}
	if !repeating["honk_horn"] || !repeating["flash_lights"] {
		t.Fatal("honk_horn and flash_lights act on every call")
	}
}

func TestDefaultVINFuncIsAskedEachCall(t *testing.T) {
	h := newHarness(t, &stubFleet{state: "online"}, "")
	vin := "5YJ3E1EA7KF000001"
	h.srv.DefaultVINFunc = func() string { return vin }
	h.call(t, "flash_lights", nil)
	vin = "7SAYGDEE0NF000002"
	h.call(t, "flash_lights", nil)
	if len(h.cmd.vins) != 2 || h.cmd.vins[0] == h.cmd.vins[1] {
		t.Fatalf("vins = %v", h.cmd.vins)
	}
}

func TestToCelsius(t *testing.T) {
	for _, tc := range []struct {
		t    float64
		unit string
		want float32
		ok   bool
	}{
		{70, "F", 21, true},
		{70, "", 21, true},
		{72, "f", 22, true},
		{59, "F", 15, true},
		{82, "F", 28, true},
		{20, "C", 20, true},
		{14, "C", 0, false},
		{90, "F", 0, false},
		{20, "kelvin", 0, false},
	} {
		got, err := ToCelsius(tc.t, tc.unit)
		if (err == nil) != tc.ok || (tc.ok && got != tc.want) {
			t.Errorf("ToCelsius(%v, %q) = %v, %v", tc.t, tc.unit, got, err)
		}
	}
}

func TestVehicleMCPAppResourceAndMetadata(t *testing.T) {
	ctx := context.Background()
	ct, st := mcp.NewInMemoryTransports()
	srv := &Server{Fleet: &stubFleet{state: "online"}, DefaultVIN: "7SAY"}
	ss, err := srv.MCP().Connect(ctx, st, nil)
	if err != nil {
		t.Fatal(err)
	}
	cs, err := mcp.NewClient(&mcp.Implementation{Name: "test"}, nil).Connect(ctx, ct, nil)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cs.Close(); _ = ss.Close() })

	resList, err := cs.ListResources(ctx, nil)
	if err != nil {
		t.Fatal(err)
	}
	var found *mcp.Resource
	for _, r := range resList.Resources {
		if r.URI == VehicleAppURI {
			found = r
			break
		}
	}
	if found == nil {
		t.Fatalf("resource %q not listed in %+v", VehicleAppURI, resList.Resources)
	}
	if found.MIMEType != MCPAppMIMEType {
		t.Errorf("resource MIMEType = %q, want %q", found.MIMEType, MCPAppMIMEType)
	}

	readRes, err := cs.ReadResource(ctx, &mcp.ReadResourceParams{URI: VehicleAppURI})
	if err != nil {
		t.Fatal(err)
	}
	if len(readRes.Contents) != 1 {
		t.Fatalf("ReadResource contents len = %d, want 1", len(readRes.Contents))
	}
	html := readRes.Contents[0].Text
	if readRes.Contents[0].MIMEType != MCPAppMIMEType {
		t.Errorf("ReadResource MIMEType = %q, want %q", readRes.Contents[0].MIMEType, MCPAppMIMEType)
	}
	for _, want := range []string{"ui/initialize", "ui/notifications/tool-result"} {
		if !strings.Contains(html, want) {
			t.Errorf("vehicle app HTML missing %q", want)
		}
	}

	toolsRes, err := cs.ListTools(ctx, nil)
	if err != nil {
		t.Fatal(err)
	}
	var statusTool *mcp.Tool
	for _, tool := range toolsRes.Tools {
		if tool.Name == "get_vehicle_status" {
			statusTool = tool
			break
		}
	}
	if statusTool == nil {
		t.Fatal("get_vehicle_status not listed")
	}
	uiMeta, ok := statusTool.Meta["ui"].(map[string]any)
	if !ok {
		t.Fatalf("get_vehicle_status _meta.ui = %T (%v), want map", statusTool.Meta["ui"], statusTool.Meta["ui"])
	}
	if gotURI, _ := uiMeta["resourceUri"].(string); gotURI != VehicleAppURI {
		t.Errorf("get_vehicle_status _meta.ui.resourceUri = %q, want %q", gotURI, VehicleAppURI)
	}
}
