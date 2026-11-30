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
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

const sampleVehicleData = `{
  "vin": "7SAY", "display_name": "Ludo", "state": "online",
  "charge_state": {"battery_level": 64, "battery_range": 201.3, "charging_state": "Charging", "charge_limit_soc": 80,
                   "minutes_to_full_charge": 45, "charger_power": 11, "charge_current_request": 48, "charge_port_door_open": true},
  "climate_state": {"inside_temp": 20, "outside_temp": 10.5, "driver_temp_setting": 21, "is_climate_on": true, "climate_keeper_mode": "off"},
  "drive_state": {"latitude": 34.05, "longitude": -118.25, "heading": 90, "shift_state": null, "speed": null},
  "vehicle_state": {"locked": false, "sentry_mode": true, "odometer": 12345.67, "car_version": "2026.38.4",
                    "df": 1, "dr": 0, "pf": 0, "pr": 0, "ft": 0, "rt": 1, "fd_window": 0, "rd_window": 0, "fp_window": 1, "rp_window": 0},
  "some_future_field": {"ignored": true}
}`

func TestSummarize(t *testing.T) {
	var d VehicleData
	if err := json.Unmarshal([]byte(sampleVehicleData), &d); err != nil {
		t.Fatal(err)
	}
	s := Summarize(d)
	if s.Battery.LevelPercent != 64 || s.Battery.MinutesToFull != 45 || !s.Battery.ChargePortOpen {
		t.Errorf("battery = %+v", s.Battery)
	}
	if *s.Climate.InsideF != 68 || *s.Climate.OutsideF != 50.9 || s.Climate.TargetF != 69.8 || s.Climate.KeeperMode != "" {
		t.Errorf("climate = %+v", s.Climate)
	}
	if s.Security.Locked || !s.Security.SentryMode || !s.Security.TrunkOpen || s.Security.FrunkOpen {
		t.Errorf("security = %+v", s.Security)
	}
	if strings.Join(s.Security.OpenDoors, ",") != "driver front" || strings.Join(s.Security.OpenWindows, ",") != "passenger front" {
		t.Errorf("openings = %v / %v", s.Security.OpenDoors, s.Security.OpenWindows)
	}
	if s.Location == nil || s.Location.Latitude != 34.05 || *s.Location.Heading != 90 {
		t.Errorf("location = %+v", s.Location)
	}
	if s.Driving != nil {
		t.Errorf("a parked car should have no driving block: %+v", s.Driving)
	}
	if *s.OdometerMiles != 12345.7 || s.SoftwareVersion != "2026.38.4" {
		t.Errorf("odometer/version = %v %q", *s.OdometerMiles, s.SoftwareVersion)
	}
}

func TestSummarizeMinutesOnlyWhileCharging(t *testing.T) {
	var d VehicleData
	_ = json.Unmarshal([]byte(`{"charge_state":{"charging_state":"Stopped","minutes_to_full_charge":30}}`), &d)
	if s := Summarize(d); s.Battery.MinutesToFull != 0 {
		t.Fatalf("minutes_to_full reported while not charging: %+v", s.Battery)
	}
}

func TestCheckSetupWalksTheSteps(t *testing.T) {
	p := Paths{Dir: t.TempDir()}
	r := CheckSetup(p)
	if r.Configured || r.LoggedIn || r.KeyCreated || len(r.NextSteps) != 1 || !strings.Contains(r.NextSteps[0], "developer.tesla.com") {
		t.Fatalf("empty dir: %+v", r)
	}
	if err := SaveConfig(p, Config{ClientID: "id", Region: RegionNA, Domain: "example.com"}); err != nil {
		t.Fatal(err)
	}
	r = CheckSetup(p)
	if !r.Configured || r.KeyCreated || !strings.Contains(strings.Join(r.NextSteps, " "), "teslactl login") {
		t.Fatalf("configured only: %+v", r)
	}
	if _, err := EnsureKeyPair(p); err != nil {
		t.Fatal(err)
	}
	if err := SaveToken(p.Tokens(), Token{AccessToken: "a", ExpiresAt: time.Now().Add(time.Hour)}); err != nil {
		t.Fatal(err)
	}
	r = CheckSetup(p)
	if !r.Configured || !r.KeyCreated || !r.LoggedIn || r.PairingURL != "https://tesla.com/_ak/example.com" {
		t.Fatalf("complete: %+v", r)
	}
}

func TestAuditAppends(t *testing.T) {
	path := filepath.Join(t.TempDir(), "a", "audit.log")
	a := &Audit{Path: path}
	for i := 0; i < 3; i++ {
		if err := a.Record(AuditEntry{Tool: "lock_doors", VIN: "7SAY", OK: true}); err != nil {
			t.Fatal(err)
		}
	}
	data, _ := os.ReadFile(path)
	if n := strings.Count(string(data), "\n"); n != 3 {
		t.Fatalf("%d lines, want 3", n)
	}
	var nilAudit *Audit
	if err := nilAudit.Record(AuditEntry{}); err != nil {
		t.Fatal(err)
	}
}
