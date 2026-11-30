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
	"errors"
	"fmt"
	"os"

	"github.com/teslamotors/vehicle-command/pkg/account"
	"github.com/teslamotors/vehicle-command/pkg/cache"
	"github.com/teslamotors/vehicle-command/pkg/protocol"
)

// UserAgent names this app to Tesla.
const UserAgent = "vitruvian-tesla-mcp"

// Car is the part of Tesla's signed-command client the tools use. Tesla's
// *vehicle.Vehicle satisfies it; tests use a fake.
type Car interface {
	Lock(ctx context.Context) error
	Unlock(ctx context.Context) error
	ClimateOn(ctx context.Context) error
	ClimateOff(ctx context.Context) error
	ChangeClimateTemp(ctx context.Context, driverCelsius, passengerCelsius float32) error
	ChargeStart(ctx context.Context) error
	ChargeStop(ctx context.Context) error
	ChangeChargeLimit(ctx context.Context, percent int32) error
	SetChargingAmps(ctx context.Context, amps int32) error
	ChargePortOpen(ctx context.Context) error
	ChargePortClose(ctx context.Context) error
	HonkHorn(ctx context.Context) error
	FlashLights(ctx context.Context) error
	OpenTrunk(ctx context.Context) error
	CloseTrunk(ctx context.Context) error
	OpenFrunk(ctx context.Context) error
	VentWindows(ctx context.Context) error
	CloseWindows(ctx context.Context) error
	SetSentryMode(ctx context.Context, on bool) error
}

// Commander runs fn against the car over a signed session.
type Commander interface {
	Do(ctx context.Context, vin string, fn func(context.Context, Car) error) error
}

// ErrKeyNotPaired means the car does not know this app's key yet.
var ErrKeyNotPaired = errors.New("the car has not accepted this app's key yet: open the pairing link (teslactl pair) on the phone with the Tesla app, tap Approve, then try again")

// SignedCommander sends commands signed with the local private key, using
// Tesla's own Go library. This is the same signing Tesla's tesla-http-proxy
// does, done in-process so nothing else has to run.
type SignedCommander struct {
	Paths Paths
	Token func(context.Context) (string, error)
}

// Do opens a signed session, runs fn, and saves the session so the next
// command skips the handshake.
func (s *SignedCommander) Do(ctx context.Context, vin string, fn func(context.Context, Car) error) error {
	tok, err := s.Token(ctx)
	if err != nil {
		return err
	}
	acct, err := account.New(tok, UserAgent)
	if err != nil {
		return fmt.Errorf("reading the Tesla login: %w", err)
	}
	key, err := protocol.LoadPrivateKey(s.Paths.PrivateKey())
	if err != nil {
		return fmt.Errorf("loading the command key (run `teslactl setup`): %w", err)
	}
	sessions, err := cache.ImportFromFile(s.Paths.Sessions())
	if err != nil {
		if !errors.Is(err, os.ErrNotExist) {
			// A damaged cache only costs a handshake; start a new one.
			_ = os.Remove(s.Paths.Sessions())
		}
		sessions = cache.New(8)
	}
	car, err := acct.GetVehicle(ctx, vin, key, sessions)
	if err != nil {
		return err
	}
	if err := car.Connect(ctx); err != nil {
		return err
	}
	defer car.Disconnect()
	if err := car.StartSession(ctx, nil); err != nil {
		return explainSignedError(err)
	}
	runErr := fn(ctx, car)
	if err := car.UpdateCachedSessions(sessions); err == nil {
		if data, err := exportCache(sessions); err == nil {
			_ = WritePrivate(s.Paths.Sessions(), data)
		}
	}
	return explainSignedError(runErr)
}

// exportCache serialises the session cache. Tesla's ExportToFile writes the
// file world-readable and without truncating it, so it is not used.
func exportCache(c *cache.SessionCache) ([]byte, error) {
	var buf bytes.Buffer
	err := c.Export(&buf)
	return buf.Bytes(), err
}

func explainSignedError(err error) error {
	if err == nil {
		return nil
	}
	if errors.Is(err, protocol.ErrKeyNotPaired) {
		return ErrKeyNotPaired
	}
	return err
}
