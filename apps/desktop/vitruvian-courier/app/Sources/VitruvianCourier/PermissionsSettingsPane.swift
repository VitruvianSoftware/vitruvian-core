// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacPermissions
import SwiftUI

/// Settings ▸ Permissions: the same rows as the first-run step, live, with a button to the right System Settings pane.
struct PermissionsSettingsPane: View {
    @ObservedObject var center: PermissionCenter
    var highlightedSettingID: String? = nil

    var body: some View {
        PermissionsSettingsView(center: center)
            .settingAnchor("permissions.list", highlighted: highlightedSettingID)
    }
}
