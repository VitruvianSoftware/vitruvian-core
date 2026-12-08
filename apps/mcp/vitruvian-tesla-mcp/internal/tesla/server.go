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
	"errors"
	"fmt"
	"math"
	"strings"
	"time"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

// Version is the teslactl and MCP server version.
const Version = "0.1.0"

// Instructions tell the agent how to use the tools safely.
const Instructions = `Reads and controls the user's Tesla through Tesla's Fleet API.
If a tool says the app is not set up or not logged in, call get_setup_status and walk the user through what it lists.
get_vehicle_status does not wake a sleeping car. Waking drains a little battery and Tesla bills each wake, so only pass wake=true, or send a command, when the user wants something done now.
Commands wake the car themselves; the first one after it slept can take up to a minute.
unlock_doors, open_trunk, open_frunk, vent_windows, open_charge_port and set_sentry_mode with enabled=false make the car easier to get into. Only call them when the user asked for that exact action in this conversation, never as a side effect of another request.
Every command is written to an audit log on the user's machine.`

// FleetAPI is the REST side the tools need. *Fleet satisfies it.
type FleetAPI interface {
	Vehicles(ctx context.Context) ([]Vehicle, error)
	Vehicle(ctx context.Context, vin string) (Vehicle, error)
	VehicleData(ctx context.Context, vin string) (VehicleData, error)
	CachedVehicleData(ctx context.Context, vin string) (VehicleData, error)
	WaitOnline(ctx context.Context, vin string) error
	Navigate(ctx context.Context, vin, destination string, now time.Time) error
}

// Server wires the tools to Tesla.
type Server struct {
	Fleet      FleetAPI
	Commander  Commander
	Audit      *Audit
	DefaultVIN string
	// DefaultVINFunc, when set, is asked instead of DefaultVIN on every call,
	// so a running server follows `teslactl setup --vin`.
	DefaultVINFunc func() string
	// Setup reports what is configured. It must not touch the network.
	Setup func() SetupReport
	// WakeTimeout bounds how long a command waits for the car to wake.
	WakeTimeout time.Duration
	Now         func() time.Time
}

func (s *Server) now() time.Time {
	if s.Now != nil {
		return s.Now()
	}
	return time.Now()
}

// MCP builds the MCP server with every tool registered.
func (s *Server) MCP() *mcp.Server {
	srv := mcp.NewServer(&mcp.Implementation{Name: "vitruvian-tesla-mcp", Title: "Tesla", Version: Version},
		&mcp.ServerOptions{Instructions: Instructions})
	s.addReadTools(srv)
	s.addCommandTools(srv)
	s.addResources(srv)
	return srv
}

func boolPtr(b bool) *bool { return &b }

func readOnly(title string) *mcp.ToolAnnotations {
	return &mcp.ToolAnnotations{Title: title, ReadOnlyHint: true, OpenWorldHint: boolPtr(true)}
}

// commandAnn marks a command. sensitive commands are flagged destructive so
// clients that honour the hint ask before running them.
func commandAnn(title string, sensitive bool) *mcp.ToolAnnotations {
	return &mcp.ToolAnnotations{Title: title, DestructiveHint: boolPtr(sensitive), IdempotentHint: true, OpenWorldHint: boolPtr(true)}
}

// repeating are commands that act again on every call, so they are not
// idempotent: two calls honk twice.
var repeating = map[string]bool{"honk_horn": true, "flash_lights": true}

// maxDestination bounds a navigation destination, which is also written to
// the audit log.
const maxDestination = 200

// VINInput picks the car.
type VINInput struct {
	VIN string `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car, or the only car on the account."`
}

func (s *Server) resolveVIN(ctx context.Context, vin string) (string, error) {
	if v := strings.ToUpper(strings.TrimSpace(vin)); v != "" {
		if err := ValidateVIN(v); err != nil {
			return "", err
		}
		return v, nil
	}
	def := s.DefaultVIN
	if s.DefaultVINFunc != nil {
		def = s.DefaultVINFunc()
	}
	if def != "" {
		return def, nil
	}
	cars, err := s.Fleet.Vehicles(ctx)
	if err != nil {
		return "", err
	}
	switch len(cars) {
	case 0:
		return "", errors.New("there are no cars on this Tesla account")
	case 1:
		return cars[0].VIN, nil
	}
	names := make([]string, 0, len(cars))
	for _, c := range cars {
		names = append(names, fmt.Sprintf("%s (%s)", c.DisplayName, c.VIN))
	}
	return "", fmt.Errorf("the account has %d cars; pass vin, one of: %s", len(cars), strings.Join(names, ", "))
}

// ---- read tools ----

// SetupReport says which setup steps are done. It reads only local files.
type SetupReport struct {
	ConfigDir    string   `json:"config_dir"`
	Configured   bool     `json:"configured"`
	LoggedIn     bool     `json:"logged_in"`
	KeyCreated   bool     `json:"key_created"`
	Domain       string   `json:"domain,omitempty"`
	PublicKeyURL string   `json:"public_key_url,omitempty"`
	PairingURL   string   `json:"pairing_url,omitempty"`
	DefaultVIN   string   `json:"default_vin,omitempty"`
	NextSteps    []string `json:"next_steps,omitempty"`
}

// VehiclesOutput lists the cars.
type VehiclesOutput struct {
	Vehicles []Vehicle `json:"vehicles"`
}

// StatusInput asks for a car's status.
type StatusInput struct {
	VIN  string `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car."`
	Wake bool   `json:"wake,omitempty" jsonschema:"Wake the car if it is asleep. Off by default: waking drains a little battery and Tesla bills each wake."`
}

func (s *Server) addReadTools(srv *mcp.Server) {
	mcp.AddTool(srv, &mcp.Tool{
		Name:        "get_setup_status",
		Description: "Says which setup steps are done (config, Tesla login, command key) and what to do next. Reads local files only; never contacts Tesla.",
		Annotations: &mcp.ToolAnnotations{Title: "Setup status", ReadOnlyHint: true, OpenWorldHint: boolPtr(false)},
	}, func(context.Context, *mcp.CallToolRequest, struct{}) (*mcp.CallToolResult, SetupReport, error) {
		if s.Setup == nil {
			return nil, SetupReport{}, errors.New("setup status is not available")
		}
		return nil, s.Setup(), nil
	})

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "list_vehicles",
		Description: "Lists the cars on the Tesla account with their VIN, name and whether each is online, asleep or offline. Does not wake them.",
		Annotations: readOnly("List vehicles"),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, _ struct{}) (*mcp.CallToolResult, VehiclesOutput, error) {
		cars, err := s.Fleet.Vehicles(ctx)
		if cars == nil {
			cars = []Vehicle{}
		}
		return nil, VehiclesOutput{Vehicles: cars}, err
	})

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "get_vehicle_status",
		Description: "Battery and range, charging, cabin temperature and climate, locks, open doors, trunks and windows, sentry mode, location, gear and speed, odometer and software version. If the car is asleep it does not wake it: it returns the last values the car reported to Tesla (no location, possibly hours old), unless wake=true.",
		Annotations: readOnly("Vehicle status"),
		Meta:        vehicleAppMeta(),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, in StatusInput) (*mcp.CallToolResult, Status, error) {
		vin, err := s.resolveVIN(ctx, in.VIN)
		if err != nil {
			return nil, Status{}, err
		}
		car, err := s.Fleet.Vehicle(ctx, vin)
		if err != nil {
			return nil, Status{}, err
		}
		if car.State != "online" {
			if !in.Wake {
				return nil, s.asleepStatus(ctx, vin, car), nil
			}
			wctx, cancel := context.WithTimeout(ctx, s.wakeTimeout())
			defer cancel()
			if err := s.Fleet.WaitOnline(wctx, vin); err != nil {
				return nil, Status{}, err
			}
		}
		data, err := s.Fleet.VehicleData(ctx, vin)
		if errors.Is(err, ErrAsleep) {
			return nil, Status{
				VIN: vin, Name: car.DisplayName, State: "asleep",
				Note: "The car fell asleep before it answered. Call again with wake=true.",
			}, nil
		}
		if err != nil {
			return nil, Status{}, err
		}
		return nil, Summarize(data), nil
	})
}

// asleepStatus answers for a sleeping car from Tesla's cache, which never
// wakes it. The cache has no location and can be hours old.
func (s *Server) asleepStatus(ctx context.Context, vin string, car Vehicle) Status {
	wakeHint := " Call again with wake=true for live data and location (waking takes up to a minute)."
	data, err := s.Fleet.CachedVehicleData(ctx, vin)
	if err != nil {
		return Status{
			VIN: vin, Name: car.DisplayName, State: car.State,
			Note: "The car is " + car.State + " and Tesla has no recent cached data." + wakeHint,
		}
	}
	st := Summarize(data)
	st.VIN, st.Name, st.State = vin, car.DisplayName, car.State
	st.Location, st.Driving = nil, nil
	st.Note = "The car is " + car.State + ": these are the last values it reported to Tesla, possibly hours old, and exclude location." + wakeHint
	return st
}

func (s *Server) wakeTimeout() time.Duration {
	if s.WakeTimeout > 0 {
		return s.WakeTimeout
	}
	return 75 * time.Second
}

// ---- command tools ----

// CommandOutput is what every command returns.
type CommandOutput struct {
	VIN     string `json:"vin"`
	Done    bool   `json:"done"`
	Message string `json:"message"`
}

// run wakes the car, sends one signed command, and records it in the audit log.
func (s *Server) run(ctx context.Context, tool, vinArg string, args map[string]any, fn func(context.Context, Car) error, done string) (*mcp.CallToolResult, CommandOutput, error) {
	vin, err := s.resolveVIN(ctx, vinArg)
	if err != nil {
		return nil, CommandOutput{}, err
	}
	note, err := s.audited(ctx, tool, vin, args, func(ctx context.Context) error { return s.Commander.Do(ctx, vin, fn) })
	if err != nil {
		return nil, CommandOutput{}, err
	}
	return nil, CommandOutput{VIN: vin, Done: true, Message: done + note}, nil
}

// audited writes the request to the audit log, sends it, and writes the
// result. A command is never sent unless its request is on record: if the log
// cannot be written, the command is refused.
func (s *Server) audited(ctx context.Context, tool, vin string, args map[string]any, send func(context.Context) error) (note string, err error) {
	start := s.now()
	if err := s.Audit.Record(AuditEntry{Time: start, Phase: "requested", Tool: tool, VIN: vin, Args: args}); err != nil {
		return "", fmt.Errorf("refusing to send %s: the audit log cannot be written (%v)", tool, err)
	}
	err = s.wakeThen(ctx, vin, send)
	e := AuditEntry{Time: s.now(), Phase: "result", Tool: tool, VIN: vin, Args: args, OK: err == nil, Elapsed: s.now().Sub(start).Round(time.Millisecond).String()}
	if err != nil {
		e.Error = err.Error()
	}
	if werr := s.Audit.Record(e); werr != nil {
		note = " (The request is in the audit log, but its result could not be written: " + werr.Error() + ")"
		if err != nil {
			err = fmt.Errorf("%w%s", err, note)
		}
	}
	return note, err
}

func (s *Server) wakeThen(ctx context.Context, vin string, fn func(context.Context) error) error {
	wctx, cancel := context.WithTimeout(ctx, s.wakeTimeout())
	defer cancel()
	if err := s.Fleet.WaitOnline(wctx, vin); err != nil {
		return err
	}
	cctx, cancel2 := context.WithTimeout(ctx, 45*time.Second)
	defer cancel2()
	return fn(cctx)
}

type simpleCommand struct {
	name, title, description, done string
	sensitive                      bool
	// do is a method expression such as Car.Lock.
	do func(Car, context.Context) error
}

var simpleCommands = []simpleCommand{
	{"lock_doors", "Lock", "Locks the doors.", "Doors locked.", false, Car.Lock},
	{"unlock_doors", "Unlock", "Unlocks the doors. Only when the user asked to unlock the car.", "Doors unlocked.", true, Car.Unlock},
	{"start_climate", "Start climate", "Turns the climate system on to heat or cool the cabin to its set temperature.", "Climate on.", false, Car.ClimateOn},
	{"stop_climate", "Stop climate", "Turns the climate system off.", "Climate off.", false, Car.ClimateOff},
	{"start_charging", "Start charging", "Starts charging, if the car is plugged in and below its charge limit.", "Charging started.", false, Car.ChargeStart},
	{"stop_charging", "Stop charging", "Stops charging.", "Charging stopped.", false, Car.ChargeStop},
	{"open_charge_port", "Open charge port", "Opens the charge port door, which also unlatches a connected cable. Only when the user asked.", "Charge port open.", true, Car.ChargePortOpen},
	{"close_charge_port", "Close charge port", "Closes the charge port door.", "Charge port closed.", false, Car.ChargePortClose},
	{"honk_horn", "Honk horn", "Honks the horn once.", "Horn honked.", false, Car.HonkHorn},
	{"flash_lights", "Flash lights", "Flashes the headlights once.", "Lights flashed.", false, Car.FlashLights},
	{"open_trunk", "Open trunk", "Opens the rear trunk (liftgate). Only when the user asked.", "Trunk opening.", true, Car.OpenTrunk},
	{"close_trunk", "Close trunk", "Closes the powered rear trunk (liftgate).", "Trunk closing.", false, Car.CloseTrunk},
	{"open_frunk", "Open frunk", "Opens the front trunk. It cannot be closed remotely. Only when the user asked.", "Frunk open.", true, Car.OpenFrunk},
	{"vent_windows", "Vent windows", "Lowers all windows slightly to vent the cabin. Only when the user asked.", "Windows vented.", true, Car.VentWindows},
	{"close_windows", "Close windows", "Closes all windows.", "Windows closed.", false, Car.CloseWindows},
}

// TemperatureInput sets the cabin temperature.
type TemperatureInput struct {
	VIN         string  `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car."`
	Temperature float64 `json:"temperature" jsonschema:"Target cabin temperature, 59 to 82 °F or 15 to 28 °C."`
	Unit        string  `json:"unit,omitempty" jsonschema:"F or C. Defaults to F."`
}

// PercentInput sets the charge limit.
type PercentInput struct {
	VIN     string `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car."`
	Percent int    `json:"percent" jsonschema:"Charge limit, 50 to 100 percent."`
}

// AmpsInput sets the charging current.
type AmpsInput struct {
	VIN  string `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car."`
	Amps int    `json:"amps" jsonschema:"Charging current in amps, 1 to 48. The charger may cap it lower."`
}

// SentryInput turns sentry mode on or off.
type SentryInput struct {
	VIN     string `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car."`
	Enabled bool   `json:"enabled" jsonschema:"true turns sentry mode on, false turns it off."`
}

// NavigationInput sends a destination.
type NavigationInput struct {
	VIN         string `json:"vin,omitempty" jsonschema:"The car's VIN. Omit it to use the default car."`
	Destination string `json:"destination" jsonschema:"An address, a place name such as 'Whole Foods Market Pasadena', or 'latitude,longitude'."`
}

// ToCelsius converts and range-checks a cabin temperature.
func ToCelsius(t float64, unit string) (float32, error) {
	c := t
	switch strings.ToUpper(strings.TrimSpace(unit)) {
	case "", "F":
		c = (t - 32) * 5 / 9
	case "C":
	default:
		return 0, fmt.Errorf("unit must be F or C, not %q", unit)
	}
	c = math.Round(c*2) / 2 // the car takes half degrees
	if c < 15 || c > 28 {
		return 0, fmt.Errorf("%.1f°%s is outside what the car accepts (59–82 °F, 15–28 °C)", t, strings.ToUpper(unit))
	}
	return float32(c), nil
}

func (s *Server) addCommandTools(srv *mcp.Server) {
	for _, c := range simpleCommands {
		ann := commandAnn(c.title, c.sensitive)
		ann.IdempotentHint = !repeating[c.name]
		mcp.AddTool(srv, &mcp.Tool{Name: c.name, Description: c.description, Annotations: ann},
			func(ctx context.Context, _ *mcp.CallToolRequest, in VINInput) (*mcp.CallToolResult, CommandOutput, error) {
				return s.run(ctx, c.name, in.VIN, nil, func(ctx context.Context, car Car) error { return c.do(car, ctx) }, c.done)
			})
	}

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "set_cabin_temperature",
		Description: "Sets the driver and passenger target temperature. It does not turn climate on; call start_climate for that.",
		Annotations: commandAnn("Set temperature", false),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, in TemperatureInput) (*mcp.CallToolResult, CommandOutput, error) {
		c, err := ToCelsius(in.Temperature, in.Unit)
		if err != nil {
			return nil, CommandOutput{}, err
		}
		args := map[string]any{"temperature": in.Temperature, "unit": in.Unit}
		return s.run(ctx, "set_cabin_temperature", in.VIN, args,
			func(ctx context.Context, car Car) error { return car.ChangeClimateTemp(ctx, c, c) },
			fmt.Sprintf("Cabin set to %.1f °C (%.0f °F).", c, float64(c)*9/5+32))
	})

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "set_charge_limit",
		Description: "Sets the charge limit. Tesla suggests 80–90% for daily driving and 100% only before a long trip.",
		Annotations: commandAnn("Set charge limit", false),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, in PercentInput) (*mcp.CallToolResult, CommandOutput, error) {
		if in.Percent < 50 || in.Percent > 100 {
			return nil, CommandOutput{}, fmt.Errorf("charge limit must be 50 to 100, not %d", in.Percent)
		}
		return s.run(ctx, "set_charge_limit", in.VIN, map[string]any{"percent": in.Percent},
			func(ctx context.Context, car Car) error { return car.ChangeChargeLimit(ctx, int32(in.Percent)) },
			fmt.Sprintf("Charge limit set to %d%%.", in.Percent))
	})

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "set_charging_amps",
		Description: "Sets the charging current. Lower it to charge more gently or to share a circuit.",
		Annotations: commandAnn("Set charging amps", false),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, in AmpsInput) (*mcp.CallToolResult, CommandOutput, error) {
		if in.Amps < 1 || in.Amps > 48 {
			return nil, CommandOutput{}, fmt.Errorf("charging current must be 1 to 48 amps, not %d", in.Amps)
		}
		return s.run(ctx, "set_charging_amps", in.VIN, map[string]any{"amps": in.Amps},
			func(ctx context.Context, car Car) error { return car.SetChargingAmps(ctx, int32(in.Amps)) },
			fmt.Sprintf("Charging current set to %d A.", in.Amps))
	})

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "set_sentry_mode",
		Description: "Turns sentry mode (cameras watch and record around the parked car) on or off. Turning it off only when the user asked.",
		Annotations: commandAnn("Sentry mode", true),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, in SentryInput) (*mcp.CallToolResult, CommandOutput, error) {
		msg := "Sentry mode off."
		if in.Enabled {
			msg = "Sentry mode on."
		}
		return s.run(ctx, "set_sentry_mode", in.VIN, map[string]any{"enabled": in.Enabled},
			func(ctx context.Context, car Car) error { return car.SetSentryMode(ctx, in.Enabled) }, msg)
	})

	mcp.AddTool(srv, &mcp.Tool{
		Name:        "send_navigation",
		Description: "Sends a destination to the car's map, replacing any active route.",
		Annotations: commandAnn("Send destination", false),
	}, func(ctx context.Context, _ *mcp.CallToolRequest, in NavigationInput) (*mcp.CallToolResult, CommandOutput, error) {
		dest := strings.TrimSpace(in.Destination)
		if dest == "" {
			return nil, CommandOutput{}, errors.New("destination is empty")
		}
		if n := len([]rune(dest)); n > maxDestination {
			return nil, CommandOutput{}, fmt.Errorf("destination is %d characters; keep it under %d", n, maxDestination)
		}
		vin, err := s.resolveVIN(ctx, in.VIN)
		if err != nil {
			return nil, CommandOutput{}, err
		}
		note, err := s.audited(ctx, "send_navigation", vin, map[string]any{"destination": dest},
			func(ctx context.Context) error { return s.Fleet.Navigate(ctx, vin, dest, s.now()) })
		if err != nil {
			return nil, CommandOutput{}, err
		}
		return nil, CommandOutput{VIN: vin, Done: true, Message: "Destination sent: " + dest + note}, nil
	})
}
