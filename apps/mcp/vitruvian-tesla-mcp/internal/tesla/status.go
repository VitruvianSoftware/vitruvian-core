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
	"errors"
	"math"
	"os"
)

// Status is the car's state, trimmed and labelled for a reader. Tesla reports
// temperatures in Celsius and distances and speeds in miles; both are kept,
// with Fahrenheit added.
type Status struct {
	VIN             string          `json:"vin"`
	Name            string          `json:"name,omitempty"`
	State           string          `json:"state"`
	Note            string          `json:"note,omitempty"`
	Battery         *BatteryStatus  `json:"battery,omitempty"`
	Climate         *ClimateStatus  `json:"climate,omitempty"`
	Security        *SecurityStatus `json:"security,omitempty"`
	Location        *LocationStatus `json:"location,omitempty"`
	Driving         *DrivingStatus  `json:"driving,omitempty"`
	OdometerMiles   *float64        `json:"odometer_miles,omitempty"`
	SoftwareVersion string          `json:"software_version,omitempty"`
}

// BatteryStatus is charge and charging.
type BatteryStatus struct {
	LevelPercent       int     `json:"level_percent"`
	RangeMiles         float64 `json:"range_miles"`
	ChargingState      string  `json:"charging_state"`
	ChargeLimitPercent int     `json:"charge_limit_percent"`
	MinutesToFull      int     `json:"minutes_to_full,omitempty"`
	ChargerPowerKW     float64 `json:"charger_power_kw,omitempty"`
	RequestedAmps      int     `json:"requested_amps,omitempty"`
	EnergyAddedKWh     float64 `json:"energy_added_kwh,omitempty"`
	ChargePortOpen     bool    `json:"charge_port_open"`
}

// ClimateStatus is the cabin.
type ClimateStatus struct {
	On              bool     `json:"on"`
	InsideC         *float64 `json:"inside_c,omitempty"`
	InsideF         *float64 `json:"inside_f,omitempty"`
	OutsideC        *float64 `json:"outside_c,omitempty"`
	OutsideF        *float64 `json:"outside_f,omitempty"`
	TargetC         float64  `json:"target_c"`
	TargetF         float64  `json:"target_f"`
	Preconditioning bool     `json:"preconditioning"`
	KeeperMode      string   `json:"keeper_mode,omitempty"`
}

// SecurityStatus is locks and openings.
type SecurityStatus struct {
	Locked      bool     `json:"locked"`
	SentryMode  bool     `json:"sentry_mode"`
	OpenDoors   []string `json:"open_doors"`
	OpenWindows []string `json:"open_windows"`
	FrunkOpen   bool     `json:"frunk_open"`
	TrunkOpen   bool     `json:"trunk_open"`
	UserPresent bool     `json:"someone_in_car"`
}

// LocationStatus is where the car is.
type LocationStatus struct {
	Latitude  float64 `json:"latitude"`
	Longitude float64 `json:"longitude"`
	Heading   *int    `json:"heading,omitempty"`
}

// DrivingStatus is gear and speed. Gear is empty or "P" when parked.
type DrivingStatus struct {
	Gear     string   `json:"gear,omitempty"`
	SpeedMPH *float64 `json:"speed_mph,omitempty"`
}

func toF(c float64) float64 { return math.Round((c*9/5+32)*10) / 10 }

func fPtr(c *float64) *float64 {
	if c == nil {
		return nil
	}
	f := toF(*c)
	return &f
}

// Summarize turns raw vehicle_data into a Status.
func Summarize(d VehicleData) Status {
	s := Status{VIN: d.VIN, Name: d.DisplayName, State: d.State}
	if s.State == "" {
		s.State = "online"
	}
	if c := d.ChargeState; c != nil {
		s.Battery = &BatteryStatus{
			LevelPercent: c.BatteryLevel, RangeMiles: c.BatteryRange, ChargingState: c.ChargingState,
			ChargeLimitPercent: c.ChargeLimitSOC, ChargerPowerKW: c.ChargerPower,
			RequestedAmps: c.ChargeCurrentRequest, EnergyAddedKWh: c.ChargeEnergyAdded,
			ChargePortOpen: c.ChargePortDoorOpen,
		}
		if c.ChargingState == "Charging" {
			s.Battery.MinutesToFull = c.MinutesToFullCharge
		}
	}
	if c := d.ClimateState; c != nil {
		s.Climate = &ClimateStatus{
			On: c.IsClimateOn, InsideC: c.InsideTemp, InsideF: fPtr(c.InsideTemp),
			OutsideC: c.OutsideTemp, OutsideF: fPtr(c.OutsideTemp),
			TargetC: c.DriverTempSetting, TargetF: toF(c.DriverTempSetting),
			Preconditioning: c.IsPreconditioning,
		}
		if c.ClimateKeeperMode != "off" {
			s.Climate.KeeperMode = c.ClimateKeeperMode
		}
	}
	if v := d.VehicleState; v != nil {
		sec := &SecurityStatus{
			Locked: v.Locked, SentryMode: v.SentryMode, FrunkOpen: v.FrontTrunk != 0, TrunkOpen: v.RearTrunk != 0,
			UserPresent: v.IsUserPresent, OpenDoors: []string{}, OpenWindows: []string{},
		}
		for _, o := range []struct {
			name string
			v    int
		}{{"driver front", v.DriverFrontDoor}, {"driver rear", v.DriverRearDoor}, {"passenger front", v.PassengerFront}, {"passenger rear", v.PassengerRear}} {
			if o.v != 0 {
				sec.OpenDoors = append(sec.OpenDoors, o.name)
			}
		}
		for _, o := range []struct {
			name string
			v    int
		}{{"driver front", v.DriverFrontWindow}, {"driver rear", v.DriverRearWindow}, {"passenger front", v.PassFrontWindow}, {"passenger rear", v.PassRearWindow}} {
			if o.v != 0 {
				sec.OpenWindows = append(sec.OpenWindows, o.name)
			}
		}
		s.Security = sec
		odo := math.Round(v.Odometer*10) / 10
		s.OdometerMiles = &odo
		s.SoftwareVersion = v.CarVersion
	}
	if dr := d.DriveState; dr != nil {
		if dr.Latitude != nil && dr.Longitude != nil {
			s.Location = &LocationStatus{Latitude: *dr.Latitude, Longitude: *dr.Longitude, Heading: dr.Heading}
		}
		ds := &DrivingStatus{SpeedMPH: dr.Speed}
		if dr.ShiftState != nil {
			ds.Gear = *dr.ShiftState
		}
		if ds.Gear != "" || ds.SpeedMPH != nil {
			s.Driving = ds
		}
	}
	return s
}

// CheckSetup reports which setup steps are done, from local files only.
func CheckSetup(p Paths) SetupReport {
	r := SetupReport{ConfigDir: p.Dir}
	cfg, err := LoadConfig(p)
	switch {
	case errors.Is(err, os.ErrNotExist):
		r.NextSteps = append(r.NextSteps, "Create an app at https://developer.tesla.com, then run `teslactl setup --client-id <id> --domain <your domain>` in a terminal.")
	case err != nil:
		r.NextSteps = append(r.NextSteps, "Fix the config file: "+err.Error())
	default:
		if verr := cfg.Validate(); verr != nil {
			r.NextSteps = append(r.NextSteps, verr.Error())
		} else {
			r.Configured = true
		}
		if cfg.Domain != "" {
			r.Domain, r.PublicKeyURL, r.PairingURL = cfg.Domain, cfg.PublicKeyURL(), cfg.PairingURL()
		}
		r.DefaultVIN = cfg.VIN
	}
	if _, err := os.Stat(p.PrivateKey()); err == nil {
		r.KeyCreated = true
	} else if r.Configured {
		r.NextSteps = append(r.NextSteps, "Run `teslactl setup` again to create the command key.")
	}
	if _, err := LoadToken(p.Tokens()); err == nil {
		r.LoggedIn = true
	} else if r.Configured {
		r.NextSteps = append(r.NextSteps, "Run `teslactl login` in a terminal to sign in to Tesla.")
	}
	if r.Configured && r.KeyCreated {
		r.NextSteps = append(r.NextSteps,
			"If commands fail with a key error: host public-key.pem at "+r.PublicKeyURL+", run `teslactl register` once, then open "+r.PairingURL+" on the phone with the Tesla app and approve the key. `teslactl doctor` checks each step.")
	}
	return r
}
