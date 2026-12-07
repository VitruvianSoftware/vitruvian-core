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

// Command vitruvian-tesla-tool implements the Protocol 2 Vitruvian Atrium
// extension (dev.vitruvian.tesla) in Go using the existing teslactl signing
// keys, wake budget, and audit log.
package main

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"strings"
	"time"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit/ui"

	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla"
)

// Deps holds the Tesla backend dependencies for the extension.
type Deps struct {
	Fleet      tesla.FleetAPI
	Commander  tesla.Commander
	Audit      *tesla.Audit
	DefaultVIN func() string
	Setup      func() tesla.SetupReport
	DryRun     bool
	WakeWait   time.Duration
	Now        func() time.Time
}

type sensitiveAction struct {
	id    string
	label string
	run   func(context.Context, tesla.Car) error
	done  string
}

var sensitiveActions = map[string]sensitiveAction{
	"ask_unlock": {
		id: "unlock_doors", label: "Unlock doors", done: "Doors unlocked.",
		run: func(ctx context.Context, car tesla.Car) error { return car.Unlock(ctx) },
	},
	"ask_open_trunk": {
		id: "open_trunk", label: "Open rear trunk", done: "Trunk opening.",
		run: func(ctx context.Context, car tesla.Car) error { return car.OpenTrunk(ctx) },
	},
	"ask_open_frunk": {
		id: "open_frunk", label: "Open frunk (cannot close remotely)", done: "Frunk open.",
		run: func(ctx context.Context, car tesla.Car) error { return car.OpenFrunk(ctx) },
	},
	"ask_vent_windows": {
		id: "vent_windows", label: "Vent all windows", done: "Windows vented.",
		run: func(ctx context.Context, car tesla.Car) error { return car.VentWindows(ctx) },
	},
	"ask_open_charge_port": {
		id: "open_charge_port", label: "Open charge port", done: "Charge port open.",
		run: func(ctx context.Context, car tesla.Car) error { return car.ChargePortOpen(ctx) },
	},
	"ask_sentry_off": {
		id: "sentry_off", label: "Turn off Sentry Mode", done: "Sentry mode off.",
		run: func(ctx context.Context, car tesla.Car) error { return car.SetSentryMode(ctx, false) },
	},
}

type extensionState struct {
	deps           Deps
	lastStatus     *tesla.Status
	lastUpdated    time.Time
	lastNotice     string
	lastError      string
	pendingConfirm string
	showStatus     bool
	tempUnit       string
	island         *toolkit.PanelHandle
	settings       *toolkit.PanelHandle
}

// NewTool builds the Atrium tool with default stdin/stdout transport.
func NewTool(deps Deps) *toolkit.Tool {
	return NewToolWithIO(deps, os.Stdin, os.Stdout)
}

// NewToolWithIO builds the Atrium tool over custom streams for testing.
func NewToolWithIO(deps Deps, in io.Reader, out io.Writer) *toolkit.Tool {
	tool := toolkit.NewLink(tesla.Version, in, out)
	st := &extensionState{
		deps:       deps,
		showStatus: true,
		tempUnit:   "F",
	}

	tool.OnStart = func(app *toolkit.App) {
		st.loadPrefs(app)
		_ = st.syncClosedIslandStatus(app)
	}
	tool.OnPreferencesChanged = func(app *toolkit.App, values map[string]any) {
		if v, ok := values["showIslandStatus"].(bool); ok {
			st.showStatus = v
		}
		if u, ok := values["tempUnit"].(string); ok {
			st.tempUnit = normalizeUnit(u)
		}
		_ = st.syncClosedIslandStatus(app)
		if st.settings != nil {
			st.settings.Render(st.settingsPage(app))
		}
	}

	st.island = tool.Panel("tesla",
		func(app *toolkit.App, _ *toolkit.PanelHandle) (*toolkit.UITree, error) {
			if st.lastStatus == nil && st.isReady() && !st.deps.DryRun {
				_ = st.refresh(context.Background(), false)
				_ = st.syncClosedIslandStatus(app)
			}
			page := st.islandPage(app)
			return &page, nil
		},
		func(app *toolkit.App, _ *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			if err := st.handleIslandEvent(context.Background(), app, event); err != nil {
				return toolkit.Keep(), err
			}
			return toolkit.Page(st.islandPage(app)), nil
		},
	)

	st.settings = tool.Panel("settings",
		func(app *toolkit.App, _ *toolkit.PanelHandle) (*toolkit.UITree, error) {
			page := st.settingsPage(app)
			return &page, nil
		},
		func(app *toolkit.App, _ *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			st.handleSettingsEvent(app, event)
			return toolkit.Page(st.settingsPage(app)), nil
		},
	)

	st.registerCommands(tool)
	return tool
}

func (s *extensionState) registerCommands(tool *toolkit.Tool) {
	tool.Command("refreshStatus", func(ctx context.Context, app *toolkit.App) error {
		if err := s.requireReady(); err != nil {
			return err
		}
		if err := s.refresh(ctx, false); err != nil {
			return toolkit.Refuse(err.Error())
		}
		_ = s.syncClosedIslandStatus(app)
		s.island.Render(s.islandPage(app))
		if s.lastStatus != nil && s.lastStatus.Battery != nil {
			_ = app.Notify.HUD(fmt.Sprintf("Tesla %d%% (%.0f mi)", s.lastStatus.Battery.LevelPercent, s.lastStatus.Battery.RangeMiles), "car.fill")
		}
		return nil
	})
	s.simpleCmd(tool, "startClimate", "climate_on", "Climate on.", "fanblades", func(ctx context.Context, car tesla.Car) error {
		return car.ClimateOn(ctx)
	})
	s.simpleCmd(tool, "stopClimate", "climate_off", "Climate off.", "fanblades.slash", func(ctx context.Context, car tesla.Car) error {
		return car.ClimateOff(ctx)
	})
	s.simpleCmd(tool, "lockDoors", "lock_doors", "Doors locked.", "lock.fill", func(ctx context.Context, car tesla.Car) error {
		return car.Lock(ctx)
	})
	s.simpleCmd(tool, "startCharging", "charge_start", "Charging started.", "bolt.car", func(ctx context.Context, car tesla.Car) error {
		return car.ChargeStart(ctx)
	})
	s.simpleCmd(tool, "stopCharging", "charge_stop", "Charging stopped.", "bolt.slash", func(ctx context.Context, car tesla.Car) error {
		return car.ChargeStop(ctx)
	})
	s.simpleCmd(tool, "flashLights", "flash_lights", "Lights flashed.", "lightbulb", func(ctx context.Context, car tesla.Car) error {
		return car.FlashLights(ctx)
	})

	tool.Command("sendClipboardNav", func(ctx context.Context, app *toolkit.App) error {
		if err := s.requireReady(); err != nil {
			return err
		}
		dest, ok, err := app.Clipboard.ReadText()
		if err != nil {
			return err
		}
		dest = strings.TrimSpace(dest)
		if !ok || dest == "" {
			return toolkit.Refuse("Clipboard has no destination text.")
		}
		if err := s.navigate(ctx, dest); err != nil {
			return toolkit.Refuse(err.Error())
		}
		_ = app.Notify.HUD("Sent destination to Tesla", "location")
		s.island.Render(s.islandPage(app))
		return nil
	})
}

func (s *extensionState) simpleCmd(tool *toolkit.Tool, id, auditTool, doneMsg, icon string, fn func(context.Context, tesla.Car) error) {
	tool.Command(id, func(ctx context.Context, app *toolkit.App) error {
		if err := s.requireReady(); err != nil {
			return err
		}
		if err := s.sendSigned(ctx, auditTool, nil, fn); err != nil {
			return toolkit.Refuse(err.Error())
		}
		s.lastNotice = doneMsg
		s.lastError = ""
		_ = s.refresh(ctx, false)
		_ = s.syncClosedIslandStatus(app)
		s.island.Render(s.islandPage(app))
		_ = app.Notify.HUD(doneMsg, icon)
		return nil
	})
}

func (s *extensionState) loadPrefs(app *toolkit.App) {
	if v, err := app.Storage.Get("showIslandStatus"); err == nil {
		if b, ok := v.(bool); ok {
			s.showStatus = b
		}
	}
	if v, err := app.Storage.Get("tempUnit"); err == nil {
		if u, ok := v.(string); ok {
			s.tempUnit = normalizeUnit(u)
		}
	}
}

func normalizeUnit(u string) string {
	if strings.EqualFold(strings.TrimSpace(u), "C") {
		return "C"
	}
	return "F"
}

func (s *extensionState) now() time.Time {
	if s.deps.Now != nil {
		return s.deps.Now()
	}
	return time.Now()
}

func (s *extensionState) wakeTimeout() time.Duration {
	if s.deps.WakeWait > 0 {
		return s.deps.WakeWait
	}
	return 75 * time.Second
}

func (s *extensionState) isReady() bool {
	if s.deps.Setup == nil {
		return false
	}
	r := s.deps.Setup()
	return r.Configured && r.LoggedIn && r.KeyCreated
}

func (s *extensionState) requireReady() error {
	if s.deps.DryRun {
		return toolkit.Refuse("Tesla dry-run mode is active.")
	}
	if s.deps.Setup == nil {
		return toolkit.Refuse("Tesla setup check unavailable.")
	}
	r := s.deps.Setup()
	if !r.Configured || !r.LoggedIn || !r.KeyCreated {
		return toolkit.Refuse("Tesla is not configured yet. Run `teslactl setup` and `teslactl login` in a terminal.")
	}
	return nil
}

func (s *extensionState) resolveVIN(ctx context.Context) (string, error) {
	if s.deps.DefaultVIN != nil {
		if vin := strings.TrimSpace(s.deps.DefaultVIN()); vin != "" {
			return strings.ToUpper(vin), nil
		}
	}
	if s.deps.Fleet == nil {
		return "", errors.New("Tesla client unavailable")
	}
	cars, err := s.deps.Fleet.Vehicles(ctx)
	if err != nil {
		return "", err
	}
	switch len(cars) {
	case 0:
		return "", errors.New("no vehicles found on this Tesla account")
	case 1:
		return cars[0].VIN, nil
	default:
		return "", fmt.Errorf("multiple vehicles on account (%d); set a default VIN with `teslactl setup --vin`", len(cars))
	}
}

func (s *extensionState) refresh(ctx context.Context, wake bool) error {
	if s.deps.DryRun {
		s.lastError = "Dry-run mode: network calls disabled."
		return errors.New(s.lastError)
	}
	vin, err := s.resolveVIN(ctx)
	if err != nil {
		s.lastError = err.Error()
		return err
	}
	car, err := s.deps.Fleet.Vehicle(ctx, vin)
	if err != nil {
		s.lastError = err.Error()
		return err
	}
	if car.State != "online" {
		if !wake {
			data, cerr := s.deps.Fleet.CachedVehicleData(ctx, vin)
			if cerr != nil {
				st := tesla.Status{
					VIN:   vin,
					Name:  car.DisplayName,
					State: car.State,
					Note:  "Car is " + car.State + " with no cached data. Tap Wake & Refresh for live status.",
				}
				s.lastStatus = &st
				s.lastUpdated = s.now()
				s.lastError = ""
				return nil
			}
			st := tesla.Summarize(data)
			st.VIN, st.Name, st.State = vin, car.DisplayName, car.State
			st.Location, st.Driving = nil, nil
			st.Note = "Car is " + car.State + "; showing cached values (excludes location)."
			s.lastStatus = &st
			s.lastUpdated = s.now()
			s.lastError = ""
			return nil
		}
		wctx, cancel := context.WithTimeout(ctx, s.wakeTimeout())
		defer cancel()
		if err := s.deps.Fleet.WaitOnline(wctx, vin); err != nil {
			s.lastError = err.Error()
			return err
		}
	}
	data, err := s.deps.Fleet.VehicleData(ctx, vin)
	if err != nil {
		s.lastError = err.Error()
		return err
	}
	st := tesla.Summarize(data)
	s.lastStatus = &st
	s.lastUpdated = s.now()
	s.lastError = ""
	return nil
}

func (s *extensionState) sendSigned(ctx context.Context, tool string, args map[string]any, fn func(context.Context, tesla.Car) error) error {
	if err := s.requireReady(); err != nil {
		return err
	}
	vin, err := s.resolveVIN(ctx)
	if err != nil {
		return err
	}
	start := s.now()
	if s.deps.Audit != nil {
		if err := s.deps.Audit.Record(tesla.AuditEntry{Time: start, Phase: "requested", Tool: tool, VIN: vin, Args: args}); err != nil {
			return fmt.Errorf("refusing %s: audit log error (%w)", tool, err)
		}
	}
	wctx, cancel := context.WithTimeout(ctx, s.wakeTimeout())
	defer cancel()
	err = s.deps.Fleet.WaitOnline(wctx, vin)
	if err == nil {
		cctx, cancel2 := context.WithTimeout(ctx, 45*time.Second)
		defer cancel2()
		err = s.deps.Commander.Do(cctx, vin, fn)
	}
	if s.deps.Audit != nil {
		entry := tesla.AuditEntry{
			Time: s.now(), Phase: "result", Tool: tool, VIN: vin, Args: args,
			OK: err == nil, Elapsed: s.now().Sub(start).Round(time.Millisecond).String(),
		}
		if err != nil {
			entry.Error = err.Error()
		}
		_ = s.deps.Audit.Record(entry)
	}
	return err
}

func (s *extensionState) navigate(ctx context.Context, dest string) error {
	if err := s.requireReady(); err != nil {
		return err
	}
	vin, err := s.resolveVIN(ctx)
	if err != nil {
		return err
	}
	start := s.now()
	if s.deps.Audit != nil {
		if err := s.deps.Audit.Record(tesla.AuditEntry{Time: start, Phase: "requested", Tool: "send_navigation", VIN: vin, Args: map[string]any{"destination": dest}}); err != nil {
			return fmt.Errorf("refusing send_navigation: audit log error (%w)", err)
		}
	}
	wctx, cancel := context.WithTimeout(ctx, s.wakeTimeout())
	defer cancel()
	err = s.deps.Fleet.WaitOnline(wctx, vin)
	if err == nil {
		err = s.deps.Fleet.Navigate(ctx, vin, dest, s.now())
	}
	if s.deps.Audit != nil {
		entry := tesla.AuditEntry{
			Time: s.now(), Phase: "result", Tool: "send_navigation", VIN: vin,
			Args: map[string]any{"destination": dest}, OK: err == nil,
			Elapsed: s.now().Sub(start).Round(time.Millisecond).String(),
		}
		if err != nil {
			entry.Error = err.Error()
		}
		_ = s.deps.Audit.Record(entry)
	}
	if err == nil {
		s.lastNotice = "Destination sent: " + dest
		s.lastError = ""
	} else {
		s.lastError = err.Error()
	}
	return err
}

func (s *extensionState) syncClosedIslandStatus(app *toolkit.App) error {
	if !s.showStatus || s.lastStatus == nil || s.lastStatus.Battery == nil {
		_, err := app.UI.Status(toolkit.StatusNone)
		return err
	}
	b := s.lastStatus.Battery
	pct := fmt.Sprintf("%d%%", b.LevelPercent)
	state := toolkit.StatusOK
	text := fmt.Sprintf("Tesla %s", pct)
	if b.ChargingState == "Charging" {
		state = toolkit.StatusBusy
		text = fmt.Sprintf("Tesla charging (%s)", pct)
	} else if s.lastStatus.Climate != nil && s.lastStatus.Climate.On {
		state = toolkit.StatusBusy
		text = fmt.Sprintf("Tesla climate on (%s)", pct)
	} else if b.LevelPercent < 20 || hasOpenings(s.lastStatus.Security) {
		state = toolkit.StatusAttention
		text = fmt.Sprintf("Tesla needs attention (%s)", pct)
	}
	_, err := app.UI.Status(state, toolkit.StatusOptions{Text: text, Icon: "car.fill", Activity: pct})
	return err
}

func hasOpenings(sec *tesla.SecurityStatus) bool {
	if sec == nil {
		return false
	}
	return sec.FrunkOpen || sec.TrunkOpen || len(sec.OpenDoors) > 0 || len(sec.OpenWindows) > 0
}

func (s *extensionState) handleIslandEvent(ctx context.Context, app *toolkit.App, event toolkit.PanelEvent) error {
	if event.Kind == "tap" {
		switch event.Block {
		case "recheck":
			s.lastError = ""
			s.lastNotice = "Checked setup at " + s.now().Format("15:04:05") + "."
			return nil
		case "refresh":
			s.pendingConfirm = ""
			if err := s.refresh(ctx, false); err != nil {
				return nil
			}
			s.lastNotice = "Status refreshed (cached)."
			return s.syncClosedIslandStatus(app)
		case "wake_refresh":
			s.pendingConfirm = ""
			if err := s.refresh(ctx, true); err != nil {
				return nil
			}
			s.lastNotice = "Live status refreshed."
			return s.syncClosedIslandStatus(app)
		case "climate_toggle":
			on := s.lastStatus != nil && s.lastStatus.Climate != nil && s.lastStatus.Climate.On
			if on {
				return s.runPanelSigned(ctx, app, "stop_climate", nil, "Climate off.", func(c context.Context, car tesla.Car) error { return car.ClimateOff(c) })
			}
			return s.runPanelSigned(ctx, app, "start_climate", nil, "Climate on.", func(c context.Context, car tesla.Car) error { return car.ClimateOn(c) })
		case "lock":
			return s.runPanelSigned(ctx, app, "lock_doors", nil, "Doors locked.", func(c context.Context, car tesla.Car) error { return car.Lock(c) })
		case "charge_toggle":
			charging := s.lastStatus != nil && s.lastStatus.Battery != nil && s.lastStatus.Battery.ChargingState == "Charging"
			if charging {
				return s.runPanelSigned(ctx, app, "stop_charging", nil, "Charging stopped.", func(c context.Context, car tesla.Car) error { return car.ChargeStop(c) })
			}
			return s.runPanelSigned(ctx, app, "start_charging", nil, "Charging started.", func(c context.Context, car tesla.Car) error { return car.ChargeStart(c) })
		case "flash":
			return s.runPanelSigned(ctx, app, "flash_lights", nil, "Lights flashed.", func(c context.Context, car tesla.Car) error { return car.FlashLights(c) })
		case "honk":
			return s.runPanelSigned(ctx, app, "honk_horn", nil, "Horn honked.", func(c context.Context, car tesla.Car) error { return car.HonkHorn(c) })
		case "close_trunk":
			return s.runPanelSigned(ctx, app, "close_trunk", nil, "Trunk closing.", func(c context.Context, car tesla.Car) error { return car.CloseTrunk(c) })
		case "close_windows":
			return s.runPanelSigned(ctx, app, "close_windows", nil, "Windows closed.", func(c context.Context, car tesla.Car) error { return car.CloseWindows(c) })
		case "close_charge_port":
			return s.runPanelSigned(ctx, app, "close_charge_port", nil, "Charge port closed.", func(c context.Context, car tesla.Car) error { return car.ChargePortClose(c) })
		case "sentry_on":
			return s.runPanelSigned(ctx, app, "set_sentry_mode", map[string]any{"enabled": true}, "Sentry mode on.", func(c context.Context, car tesla.Car) error { return car.SetSentryMode(c, true) })
		case "cancel_sensitive":
			s.pendingConfirm = ""
			return nil
		case "confirm_sensitive":
			act, ok := sensitiveActions[s.pendingConfirm]
			s.pendingConfirm = ""
			if !ok {
				return nil
			}
			return s.runPanelSigned(ctx, app, act.id, nil, act.done, act.run)
		default:
			if _, ok := sensitiveActions[event.Block]; ok {
				s.pendingConfirm = event.Block
				return nil
			}
		}
	}

	if text, ok := event.Text(); ok {
		switch event.Block {
		case "temp_target":
			var val float64
			if _, err := fmt.Sscanf(strings.TrimSpace(text), "%f", &val); err != nil {
				s.lastError = "Enter a numeric temperature."
				return nil
			}
			c, err := tesla.ToCelsius(val, s.tempUnit)
			if err != nil {
				s.lastError = err.Error()
				return nil
			}
			return s.runPanelSigned(ctx, app, "set_cabin_temperature", map[string]any{"temperature": val, "unit": s.tempUnit}, fmt.Sprintf("Target set to %.0f°%s.", val, s.tempUnit), func(cctx context.Context, car tesla.Car) error {
				return car.ChangeClimateTemp(cctx, c, c)
			})
		case "charge_limit":
			var pct int
			if _, err := fmt.Sscanf(strings.TrimSpace(text), "%d", &pct); err != nil || pct < 50 || pct > 100 {
				s.lastError = "Charge limit must be 50 to 100."
				return nil
			}
			return s.runPanelSigned(ctx, app, "set_charge_limit", map[string]any{"percent": pct}, fmt.Sprintf("Charge limit set to %d%%.", pct), func(cctx context.Context, car tesla.Car) error {
				return car.ChangeChargeLimit(cctx, int32(pct))
			})
		case "nav_dest":
			if event.Kind == "submit" && strings.TrimSpace(text) != "" {
				return s.navigate(ctx, strings.TrimSpace(text))
			}
		}
	}
	return nil
}

func (s *extensionState) runPanelSigned(ctx context.Context, app *toolkit.App, tool string, args map[string]any, done string, fn func(context.Context, tesla.Car) error) error {
	if err := s.sendSigned(ctx, tool, args, fn); err != nil {
		s.lastError = err.Error()
		s.lastNotice = ""
		return nil
	}
	s.lastNotice = done
	s.lastError = ""
	_ = s.refresh(ctx, false)
	return s.syncClosedIslandStatus(app)
}

func (s *extensionState) handleSettingsEvent(app *toolkit.App, event toolkit.PanelEvent) {
	switch event.Block {
	case "show_status":
		if on, ok := event.IsOn(); ok {
			s.showStatus = on
			_ = app.Storage.Set("showIslandStatus", on)
			_ = s.syncClosedIslandStatus(app)
		}
	case "temp_unit":
		if u, ok := event.Text(); ok {
			s.tempUnit = normalizeUnit(u)
			_ = app.Storage.Set("tempUnit", s.tempUnit)
			s.island.Render(s.islandPage(app))
		}
	}
}

func (s *extensionState) islandPage(app *toolkit.App) toolkit.UITree {
	var setup tesla.SetupReport
	if s.deps.Setup != nil {
		setup = s.deps.Setup()
	}
	if !setup.Configured || !setup.LoggedIn || !setup.KeyCreated {
		blocks := []toolkit.UIBlock{
			ui.Heading("Tesla Setup Required"),
			ui.Text("Complete the remaining `teslactl` steps in a terminal, then tap Recheck.", ui.TextOptions{Style: ui.Secondary}),
		}
		for _, step := range setup.NextSteps {
			blocks = append(blocks, ui.Text("• "+step, ui.TextOptions{Style: ui.Caption}))
		}
		if s.lastNotice != "" {
			blocks = append(blocks, ui.Text(s.lastNotice, ui.TextOptions{Style: ui.Caption}))
		}
		blocks = append(blocks, ui.Button("recheck", "Recheck", ui.ButtonOptions{Style: ui.Prominent}))
		return ui.Tree(blocks...)
	}

	title := "Tesla"
	if s.lastStatus != nil && s.lastStatus.Name != "" {
		title = s.lastStatus.Name
	}
	blocks := []toolkit.UIBlock{ui.Heading(title)}

	if s.lastStatus == nil {
		blocks = append(blocks,
			ui.Text("Status not loaded yet.", ui.TextOptions{Style: ui.Secondary}),
			ui.Button("refresh", "Refresh (Cached)", ui.ButtonOptions{Style: ui.Prominent}),
			ui.Button("wake_refresh", "Wake & Refresh"),
		)
		return ui.Tree(blocks...)
	}

	blocks = append(blocks, ui.Text(fmt.Sprintf("State: %s · %s", s.lastStatus.State, s.lastStatus.VIN), ui.TextOptions{Style: ui.Secondary}))
	if s.lastStatus.Battery != nil {
		b := s.lastStatus.Battery
		blocks = append(blocks,
			ui.Progress(float64(b.LevelPercent)/100.0, ui.ProgressOptions{Label: fmt.Sprintf("Battery: %d%% (%.0f mi)", b.LevelPercent, b.RangeMiles)}),
			ui.Text(fmt.Sprintf("Charging: %s · Limit %d%%", b.ChargingState, b.ChargeLimitPercent), ui.TextOptions{Style: ui.Caption}),
		)
	}
	if s.lastStatus.Climate != nil {
		c := s.lastStatus.Climate
		stateWord := "Off"
		if c.On {
			stateWord = "On"
		}
		blocks = append(blocks, ui.Row(s.formatClimateLine(c, stateWord), ui.RowOptions{Icon: "fanblades"}))
	}
	if s.lastStatus.Security != nil {
		sec := s.lastStatus.Security
		lockWord := "Unlocked"
		if sec.Locked {
			lockWord = "Locked"
		}
		sentryWord := "Sentry Off"
		if sec.SentryMode {
			sentryWord = "Sentry On"
		}
		blocks = append(blocks, ui.Row(lockWord+" · "+sentryWord, ui.RowOptions{Icon: "lock.fill"}))
	}
	if s.lastStatus.Note != "" {
		blocks = append(blocks, ui.Text(s.lastStatus.Note, ui.TextOptions{Style: ui.Caption}))
	}
	if s.lastNotice != "" {
		blocks = append(blocks, ui.Text(s.lastNotice, ui.TextOptions{Style: ui.Secondary}))
	}
	if s.lastError != "" {
		blocks = append(blocks, ui.Text("Error: "+s.lastError, ui.TextOptions{Style: ui.Caption}))
	}

	blocks = append(blocks, ui.Divider(),
		ui.Button("refresh", "Refresh (Cached)"),
		ui.Button("wake_refresh", "Wake & Refresh"),
	)

	climateLabel := "Start Climate"
	if s.lastStatus.Climate != nil && s.lastStatus.Climate.On {
		climateLabel = "Stop Climate"
	}
	chargeLabel := "Start Charging"
	if s.lastStatus.Battery != nil && s.lastStatus.Battery.ChargingState == "Charging" {
		chargeLabel = "Stop Charging"
	}
	blocks = append(blocks,
		ui.Button("climate_toggle", climateLabel, ui.ButtonOptions{Style: ui.Prominent}),
		ui.Button("lock", "Lock Doors"),
		ui.Button("charge_toggle", chargeLabel),
		ui.Button("flash", "Flash Lights"),
		ui.Button("honk", "Honk Horn"),
		ui.Button("close_trunk", "Close Trunk"),
		ui.Button("close_windows", "Close Windows"),
		ui.Button("close_charge_port", "Close Charge Port"),
		ui.Button("sentry_on", "Sentry On"),
	)

	blocks = append(blocks, s.tempPicker(app), s.chargeLimitPicker(app),
		ui.Field("nav_dest", ui.FieldOptions{Title: "Send destination", Placeholder: "Address or place name (press Return)"}),
		ui.Divider(),
	)

	if act, ok := sensitiveActions[s.pendingConfirm]; ok {
		blocks = append(blocks,
			ui.Text("Confirm security-sensitive action: "+act.label+"?"),
			ui.Button("confirm_sensitive", "Confirm: "+act.label, ui.ButtonOptions{Style: ui.Destructive}),
			ui.Button("cancel_sensitive", "Cancel"),
		)
	} else {
		blocks = append(blocks,
			ui.Button("ask_unlock", "Unlock Doors…"),
			ui.Button("ask_open_trunk", "Open Trunk…"),
			ui.Button("ask_open_frunk", "Open Frunk…"),
			ui.Button("ask_vent_windows", "Vent Windows…"),
			ui.Button("ask_open_charge_port", "Open Charge Port…"),
			ui.Button("ask_sentry_off", "Turn Sentry Off…"),
		)
	}

	return ui.Tree(blocks...)
}

func (s *extensionState) formatClimateLine(c *tesla.ClimateStatus, stateWord string) string {
	if s.tempUnit == "C" {
		if c.InsideC != nil {
			return fmt.Sprintf("Climate %s · Inside %.1f°C · Target %.1f°C", stateWord, *c.InsideC, c.TargetC)
		}
		return fmt.Sprintf("Climate %s · Target %.1f°C", stateWord, c.TargetC)
	}
	if c.InsideF != nil {
		return fmt.Sprintf("Climate %s · Inside %.1f°F · Target %.0f°F", stateWord, *c.InsideF, c.TargetF)
	}
	return fmt.Sprintf("Climate %s · Target %.0f°F", stateWord, c.TargetF)
}

func (s *extensionState) tempPicker(app *toolkit.App) toolkit.UIBlock {
	if !app.Supports(toolkit.FeatureChoice) {
		return ui.Field("temp_target", ui.FieldOptions{Title: "Target cabin temp (°" + s.tempUnit + ")", Kind: ui.FieldNumber, Placeholder: "70"})
	}
	var opts []toolkit.UIChoiceOption
	current := "70"
	if s.tempUnit == "C" {
		current = "21"
		for c := 18; c <= 25; c++ {
			v := fmt.Sprintf("%d", c)
			opts = append(opts, toolkit.UIChoiceOption{Value: v, Title: v + " °C"})
		}
		if s.lastStatus != nil && s.lastStatus.Climate != nil {
			v := fmt.Sprintf("%.0f", s.lastStatus.Climate.TargetC)
			for _, o := range opts {
				if o.Value == v {
					current = v
				}
			}
		}
	} else {
		for f := 64; f <= 76; f += 2 {
			v := fmt.Sprintf("%d", f)
			opts = append(opts, toolkit.UIChoiceOption{Value: v, Title: v + " °F"})
		}
		if s.lastStatus != nil && s.lastStatus.Climate != nil {
			v := fmt.Sprintf("%.0f", s.lastStatus.Climate.TargetF)
			for _, o := range opts {
				if o.Value == v {
					current = v
				}
			}
		}
	}
	return ui.Choice("temp_target", current, opts, ui.ChoiceOptions{Title: "Target cabin temp"})
}

func (s *extensionState) chargeLimitPicker(app *toolkit.App) toolkit.UIBlock {
	if !app.Supports(toolkit.FeatureChoice) {
		return ui.Field("charge_limit", ui.FieldOptions{Title: "Charge limit (%)", Kind: ui.FieldNumber, Placeholder: "80"})
	}
	opts := []toolkit.UIChoiceOption{
		{Value: "60", Title: "60%"},
		{Value: "70", Title: "70%"},
		{Value: "80", Title: "80% (Daily)"},
		{Value: "90", Title: "90%"},
		{Value: "100", Title: "100% (Trip)"},
	}
	current := "80"
	if s.lastStatus != nil && s.lastStatus.Battery != nil {
		v := fmt.Sprintf("%d", s.lastStatus.Battery.ChargeLimitPercent)
		for _, o := range opts {
			if o.Value == v {
				current = v
			}
		}
	}
	return ui.Choice("charge_limit", current, opts, ui.ChoiceOptions{Title: "Charge limit"})
}

func (s *extensionState) settingsPage(app *toolkit.App) toolkit.UITree {
	var setup tesla.SetupReport
	if s.deps.Setup != nil {
		setup = s.deps.Setup()
	}
	statusText := "Not configured — run `teslactl setup` and `teslactl login`."
	if setup.Configured && setup.LoggedIn && setup.KeyCreated {
		vin := setup.DefaultVIN
		if vin == "" {
			vin = "auto"
		}
		statusText = fmt.Sprintf("Connected (%s, default VIN: %s)", setup.Domain, vin)
	}

	unitOpts := []toolkit.UIChoiceOption{
		{Value: "F", Title: "Fahrenheit (°F)"},
		{Value: "C", Title: "Celsius (°C)"},
	}

	if !app.Supports(toolkit.FeatureSections) {
		var unitBlock toolkit.UIBlock
		if app.Supports(toolkit.FeatureChoice) {
			unitBlock = ui.Choice("temp_unit", s.tempUnit, unitOpts, ui.ChoiceOptions{Title: "Temperature unit"})
		} else {
			unitBlock = ui.Field("temp_unit", ui.FieldOptions{Title: "Temperature unit (F or C)", Value: s.tempUnit})
		}
		return ui.Tree(
			ui.Text(statusText, ui.TextOptions{Style: ui.Secondary}),
			ui.Toggle("show_status", "Show battery on closed island", s.showStatus),
			unitBlock,
		)
	}

	var unitBlock toolkit.UIBlock
	if app.Supports(toolkit.FeatureChoice) {
		unitBlock = ui.Choice("temp_unit", s.tempUnit, unitOpts, ui.ChoiceOptions{Title: "Temperature unit"})
	} else {
		unitBlock = ui.Field("temp_unit", ui.FieldOptions{Title: "Temperature unit (F or C)", Value: s.tempUnit})
	}
	return ui.Tree(
		ui.Heading("Connection", ui.HeadingOptions{Section: true}),
		ui.Text(statusText, ui.TextOptions{Style: ui.Secondary}),
		ui.Heading("Display", ui.HeadingOptions{Section: true}),
		ui.Toggle("show_status", "Show battery on closed island", s.showStatus, ui.ToggleOptions{Help: "Updates from cached reads and commands without waking a sleeping car."}),
		unitBlock,
	)
}
