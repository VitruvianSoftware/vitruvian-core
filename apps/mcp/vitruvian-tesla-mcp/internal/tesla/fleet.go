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
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"
)

// Fleet is the plain REST half of the Fleet API: reading the car, waking it,
// and the few commands Tesla does not sign end to end (navigation).
type Fleet struct {
	BaseURL string
	// BaseURLFunc, when set, is asked on every request instead of BaseURL, so
	// a long-running server follows a region changed by `teslactl setup`.
	BaseURLFunc func() (string, error)
	HTTP        *http.Client
	Token       func(context.Context) (string, error)
	// PollInterval is how often WaitOnline checks whether the car woke up.
	PollInterval time.Duration
	// Now is the clock for the wake limiter. Defaults to time.Now.
	Now func() time.Time
	// WakeLog, when set, keeps the wake budget in this file under a file
	// lock, so every teslactl process on the machine (one per agent) shares
	// it. Without it the budget is per process.
	WakeLog string

	wakeMu sync.Mutex
	wakes  map[string][]time.Time
}

func (f *Fleet) baseURL() (string, error) {
	if f.BaseURLFunc != nil {
		return f.BaseURLFunc()
	}
	return f.BaseURL, nil
}

func (f *Fleet) now() time.Time {
	if f.Now != nil {
		return f.Now()
	}
	return time.Now()
}

// maxWakesPerMinute is this process's wake budget per car. Tesla allows three
// a minute per car, shared by every app on the account, and bills each one;
// two leaves room for the owner's phone and other apps.
const maxWakesPerMinute = 2

// takeWake reports whether a wake may be sent to vin now, and if so counts it.
// The budget is shared by every call on this Fleet, so parallel or
// back-to-back commands cannot add up past the limit.
//
// With a WakeLog it fails closed: if the shared budget cannot be read under
// its lock or written back, no wake is sent and the error says why, rather
// than quietly falling back to a per-process budget.
func (f *Fleet) takeWake(vin string) (bool, error) {
	f.wakeMu.Lock()
	defer f.wakeMu.Unlock()
	now := f.now()
	if f.WakeLog != "" {
		unlock, err := lockFile(f.WakeLog + ".lock")
		if err != nil {
			return false, fmt.Errorf("not waking the car: cannot lock the shared wake budget %s: %w", f.WakeLog, err)
		}
		defer unlock()
		f.wakes = readWakeLog(f.WakeLog)
	}
	if f.wakes == nil {
		f.wakes = map[string][]time.Time{}
	}
	var recent []time.Time
	for _, t := range f.wakes[vin] {
		if now.Sub(t) < time.Minute {
			recent = append(recent, t)
		}
	}
	allowed := len(recent) < maxWakesPerMinute
	if allowed {
		recent = append(recent, now)
	}
	f.wakes[vin] = recent
	if f.WakeLog != "" && allowed {
		data, err := json.Marshal(f.wakes)
		if err == nil {
			err = WritePrivate(f.WakeLog, data)
		}
		if err != nil {
			return false, fmt.Errorf("not waking the car: cannot record the wake in %s: %w", f.WakeLog, err)
		}
	}
	return allowed, nil
}

// readWakeLog loads the shared wake times. A missing or damaged file is an
// empty budget: the worst case is one extra wake, never a stuck car.
func readWakeLog(path string) map[string][]time.Time {
	m := map[string][]time.Time{}
	data, err := os.ReadFile(path)
	if err == nil {
		_ = json.Unmarshal(data, &m)
	}
	return m
}

// APIError is a non-200 answer from the Fleet API.
type APIError struct {
	Status  int
	Message string
}

func (e *APIError) Error() string {
	return fmt.Sprintf("tesla fleet api: %d %s: %s", e.Status, http.StatusText(e.Status), e.Message)
}

// ErrAsleep means the car is asleep or offline, so it cannot answer until it
// is woken. Tesla returns HTTP 408 for this.
var ErrAsleep = errors.New("the car is asleep or offline")

// Vehicle is one car on the account.
type Vehicle struct {
	ID          int64  `json:"id"`
	VIN         string `json:"vin"`
	DisplayName string `json:"display_name"`
	// State is online, asleep or offline.
	State string `json:"state"`
}

func (f *Fleet) client() *http.Client {
	if f.HTTP != nil {
		return f.HTTP
	}
	return &http.Client{Timeout: 60 * time.Second}
}

func (f *Fleet) do(ctx context.Context, method, path string, body any, out any) error {
	var rd io.Reader
	if body != nil {
		data, err := json.Marshal(body)
		if err != nil {
			return err
		}
		rd = bytes.NewReader(data)
	}
	base, err := f.baseURL()
	if err != nil {
		return err
	}
	req, err := http.NewRequestWithContext(ctx, method, strings.TrimRight(base, "/")+path, rd)
	if err != nil {
		return err
	}
	tok, err := f.Token(ctx)
	if err != nil {
		return err
	}
	req.Header.Set("Authorization", "Bearer "+tok)
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("User-Agent", UserAgent)
	resp, err := f.client().Do(req)
	if err != nil {
		return fmt.Errorf("reaching the Tesla Fleet API: %w", err)
	}
	defer func() { _ = resp.Body.Close() }()
	data, err := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
	if err != nil {
		return err
	}
	if resp.StatusCode == http.StatusRequestTimeout {
		return ErrAsleep
	}
	if resp.StatusCode != http.StatusOK {
		var e struct {
			Error            string `json:"error"`
			ErrorDescription string `json:"error_description"`
		}
		_ = json.Unmarshal(data, &e)
		msg := strings.TrimSpace(e.Error + " " + e.ErrorDescription)
		if msg == "" {
			msg = strings.TrimSpace(string(data))
		}
		return &APIError{Status: resp.StatusCode, Message: msg}
	}
	if out == nil {
		return nil
	}
	if err := json.Unmarshal(data, out); err != nil {
		return fmt.Errorf("reading the Fleet API answer to %s: %w", path, err)
	}
	return nil
}

// Vehicles lists the cars on the account. It does not wake them.
func (f *Fleet) Vehicles(ctx context.Context) ([]Vehicle, error) {
	var r struct {
		Response []Vehicle `json:"response"`
	}
	err := f.do(ctx, http.MethodGet, "/api/1/vehicles", nil, &r)
	return r.Response, err
}

// Vehicle reads one car's summary, including whether it is awake. It does not
// wake it.
func (f *Fleet) Vehicle(ctx context.Context, vin string) (Vehicle, error) {
	var r struct {
		Response Vehicle `json:"response"`
	}
	err := f.do(ctx, http.MethodGet, "/api/1/vehicles/"+url.PathEscape(vin), nil, &r)
	return r.Response, err
}

// vehicleDataEndpoints are the sections of vehicle_data a status needs.
// location_data must be asked for by name: since 2023 the car leaves its
// position out unless the request says so.
const vehicleDataEndpoints = "charge_state;climate_state;drive_state;location_data;vehicle_state;vehicle_config"

// VehicleData reads the car's live state. It returns ErrAsleep rather than
// waking the car.
func (f *Fleet) VehicleData(ctx context.Context, vin string) (VehicleData, error) {
	var r struct {
		Response VehicleData `json:"response"`
	}
	path := "/api/1/vehicles/" + url.PathEscape(vin) + "/vehicle_data?endpoints=" + url.QueryEscape(vehicleDataEndpoints)
	err := f.do(ctx, http.MethodGet, path, nil, &r)
	return r.Response, err
}

// WakeUp asks the car to wake and returns its state at that moment, which is
// usually still asleep: waking takes ten to thirty seconds.
func (f *Fleet) WakeUp(ctx context.Context, vin string) (string, error) {
	var r struct {
		Response Vehicle `json:"response"`
	}
	err := f.do(ctx, http.MethodPost, "/api/1/vehicles/"+url.PathEscape(vin)+"/wake_up", nil, &r)
	return r.Response.State, err
}

// rewakeEvery is how long WaitOnline waits before asking again. It asks once
// and then only checks; takeWake caps the total across all calls.
const rewakeEvery = 30 * time.Second

// WaitOnline wakes the car if it is not online and waits until it is, or
// until ctx ends.
func (f *Fleet) WaitOnline(ctx context.Context, vin string) error {
	v, err := f.Vehicle(ctx, vin)
	if err != nil {
		return err
	}
	if v.State == "online" {
		return nil
	}
	interval := f.PollInterval
	if interval == 0 {
		interval = 5 * time.Second
	}
	state := v.State
	var lastWake time.Time
	for {
		due := lastWake.IsZero() || f.now().Sub(lastWake) >= rewakeEvery
		ok := false
		if due {
			var werr error
			if ok, werr = f.takeWake(vin); werr != nil {
				return werr
			}
		}
		if ok {
			lastWake = f.now()
			s, err := f.WakeUp(ctx, vin)
			if err != nil && !errors.Is(err, ErrAsleep) {
				return err
			}
			if s == "online" {
				return nil
			}
		}
		select {
		case <-ctx.Done():
			return fmt.Errorf("the car did not wake up in time (last state %q): %w", state, ctx.Err())
		case <-time.After(interval):
		}
		if v, err := f.Vehicle(ctx, vin); err == nil {
			state = v.State
			if state == "online" {
				return nil
			}
		}
	}
}

// ErrNoCache means Tesla holds no recent data for a sleeping car.
var ErrNoCache = errors.New("tesla has no cached data for this car")

// CachedVehicleData reads the last state the car reported, without contacting
// or waking it. It has no location or drive data, and can be hours old.
func (f *Fleet) CachedVehicleData(ctx context.Context, vin string) (VehicleData, error) {
	var r struct {
		Response VehicleData `json:"response"`
	}
	err := f.do(ctx, http.MethodGet, "/api/1/vehicles/"+url.PathEscape(vin)+"/vehicle_data_cached", nil, &r)
	var apiErr *APIError
	if errors.As(err, &apiErr) && (apiErr.Status == http.StatusNotFound || apiErr.Status == http.StatusPreconditionFailed) {
		return VehicleData{}, ErrNoCache
	}
	return r.Response, err
}

// Navigate sends a destination to the car's map. Tesla routes this through
// its servers to geocode the text, so it is a REST command, not a signed one.
func (f *Fleet) Navigate(ctx context.Context, vin, destination string, now time.Time) error {
	body := map[string]any{
		"type":         "share_ext_content_raw",
		"locale":       "en-US",
		"timestamp_ms": strconv.FormatInt(now.UnixMilli(), 10),
		"value":        map[string]string{"android.intent.extra.TEXT": destination},
	}
	var r struct {
		Response struct {
			Result bool   `json:"result"`
			Reason string `json:"reason"`
		} `json:"response"`
	}
	if err := f.do(ctx, http.MethodPost, "/api/1/vehicles/"+url.PathEscape(vin)+"/command/navigation_request", body, &r); err != nil {
		return err
	}
	if !r.Response.Result {
		return fmt.Errorf("the car refused the destination: %s", r.Response.Reason)
	}
	return nil
}

// KeyPaired asks Tesla whether the car has accepted this app's key, without
// waking the car. Tesla's docs do not list the paired/unpaired fields of
// fleet_status, so known is false when the answer carries neither.
func (f *Fleet) KeyPaired(ctx context.Context, vin string) (paired, known bool, err error) {
	var r struct {
		Response struct {
			KeyPairedVINs *[]string `json:"key_paired_vins"`
			UnpairedVINs  *[]string `json:"unpaired_vins"`
		} `json:"response"`
	}
	if err := f.do(ctx, http.MethodPost, "/api/1/vehicles/fleet_status", map[string][]string{"vins": {vin}}, &r); err != nil {
		return false, false, err
	}
	if r.Response.KeyPairedVINs == nil && r.Response.UnpairedVINs == nil {
		return false, false, nil
	}
	if r.Response.KeyPairedVINs != nil {
		for _, v := range *r.Response.KeyPairedVINs {
			if strings.EqualFold(v, vin) {
				return true, true, nil
			}
		}
	}
	return false, true, nil
}

// RegisterPartner tells Tesla which domain holds the app's public key. It is a
// one-time step, made with the partner token rather than the user's login.
func (f *Fleet) RegisterPartner(ctx context.Context, domain string) error {
	return f.do(ctx, http.MethodPost, "/api/1/partner_accounts", map[string]string{"domain": domain}, nil)
}

// VehicleData is the slice of vehicle_data the status tool reports. Unknown
// fields are dropped; pointers stay nil when the car leaves a section out.
type VehicleData struct {
	VIN           string             `json:"vin"`
	DisplayName   string             `json:"display_name"`
	State         string             `json:"state"`
	ChargeState   *ChargeStateData   `json:"charge_state"`
	ClimateState  *ClimateStateData  `json:"climate_state"`
	DriveState    *DriveStateData    `json:"drive_state"`
	VehicleState  *VehicleStateData  `json:"vehicle_state"`
	VehicleConfig *VehicleConfigData `json:"vehicle_config"`
}

// ChargeStateData is one section of vehicle_data.
type ChargeStateData struct {
	BatteryLevel           int     `json:"battery_level"`
	BatteryRange           float64 `json:"battery_range"`
	ChargingState          string  `json:"charging_state"`
	ChargeLimitSOC         int     `json:"charge_limit_soc"`
	MinutesToFullCharge    int     `json:"minutes_to_full_charge"`
	ChargerPower           float64 `json:"charger_power"`
	ChargeRateMPH          float64 `json:"charge_rate"`
	ChargeCurrentRequest   int     `json:"charge_current_request"`
	ChargePortDoorOpen     bool    `json:"charge_port_door_open"`
	ChargeEnergyAdded      float64 `json:"charge_energy_added"`
	ScheduledChargingStart *int64  `json:"scheduled_charging_start_time"`
}

// ClimateStateData is one section of vehicle_data.
type ClimateStateData struct {
	InsideTemp          *float64 `json:"inside_temp"`
	OutsideTemp         *float64 `json:"outside_temp"`
	DriverTempSetting   float64  `json:"driver_temp_setting"`
	IsClimateOn         bool     `json:"is_climate_on"`
	IsPreconditioning   bool     `json:"is_preconditioning"`
	ClimateKeeperMode   string   `json:"climate_keeper_mode"`
	DefrostMode         int      `json:"defrost_mode"`
	CabinOverheatActive string   `json:"cabin_overheat_protection"`
}

// DriveStateData is one section of vehicle_data.
type DriveStateData struct {
	Latitude   *float64 `json:"latitude"`
	Longitude  *float64 `json:"longitude"`
	Heading    *int     `json:"heading"`
	ShiftState *string  `json:"shift_state"`
	Speed      *float64 `json:"speed"`
}

// VehicleStateData is one section of vehicle_data.
type VehicleStateData struct {
	Locked            bool    `json:"locked"`
	SentryMode        bool    `json:"sentry_mode"`
	Odometer          float64 `json:"odometer"`
	CarVersion        string  `json:"car_version"`
	DriverFrontDoor   int     `json:"df"`
	DriverRearDoor    int     `json:"dr"`
	PassengerFront    int     `json:"pf"`
	PassengerRear     int     `json:"pr"`
	FrontTrunk        int     `json:"ft"`
	RearTrunk         int     `json:"rt"`
	DriverFrontWindow int     `json:"fd_window"`
	DriverRearWindow  int     `json:"rd_window"`
	PassFrontWindow   int     `json:"fp_window"`
	PassRearWindow    int     `json:"rp_window"`
	IsUserPresent     bool    `json:"is_user_present"`
}

// VehicleConfigData is one section of vehicle_data.
type VehicleConfigData struct {
	CarType string `json:"car_type"`
	Trim    string `json:"trim_badging"`
}
