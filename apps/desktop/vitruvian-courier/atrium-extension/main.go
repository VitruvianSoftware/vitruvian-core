// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

package main

import "os"

func main() {
	deps := Deps{
		BaseURL: os.Getenv("VITRUVIAN_COURIER_BASE_URL"),
		Offline: os.Getenv("VITRUVIAN_COURIER_OFFLINE") == "1",
	}
	NewTool(deps).Run()
}
