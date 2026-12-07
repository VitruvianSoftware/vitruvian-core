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
	"context"
	"errors"
	"fmt"
	"os"

	"github.com/VitruvianSoftware/vitruvian-tesla-mcp/internal/tesla"
)

func main() {
	paths, err := tesla.DefaultPaths()
	if err != nil {
		fmt.Fprintln(os.Stderr, "vitruvian-tesla-tool:", err)
		os.Exit(1)
	}
	current := func() (tesla.Config, error) {
		cfg, err := tesla.LoadConfig(paths)
		if errors.Is(err, os.ErrNotExist) {
			return cfg, errors.New("not set up yet: run `teslactl setup` in a terminal")
		}
		if err != nil {
			return cfg, err
		}
		if err := cfg.Validate(); err != nil {
			return cfg, fmt.Errorf("not set up: %w", err)
		}
		return cfg, nil
	}
	store := &tesla.TokenStore{LoadConfig: current, Path: paths.Tokens()}
	token := func(ctx context.Context) (string, error) {
		if _, err := current(); err != nil {
			return "", err
		}
		return store.AccessToken(ctx)
	}
	deps := Deps{
		Fleet: &tesla.Fleet{
			Token:   token,
			WakeLog: paths.Wakes(),
			BaseURLFunc: func() (string, error) {
				cfg, err := current()
				if err != nil {
					return "", err
				}
				return cfg.Region.FleetBaseURL()
			},
		},
		Commander: &tesla.SignedCommander{Paths: paths, Token: token},
		Audit:     &tesla.Audit{Path: paths.Audit()},
		DefaultVIN: func() string {
			cfg, _ := tesla.LoadConfig(paths)
			return cfg.VIN
		},
		Setup:  func() tesla.SetupReport { return tesla.CheckSetup(paths) },
		DryRun: os.Getenv("VITRUVIAN_TESLA_DRY_RUN") == "1",
	}
	NewTool(deps).Run()
}
