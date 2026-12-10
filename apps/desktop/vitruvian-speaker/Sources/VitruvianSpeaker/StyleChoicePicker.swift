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

import SwiftUI
import VitruvianSpeakerCore

/// The Style picker for Settings and the menu bar: the rows it is given
/// (`groups`), As written then one group per model, with a separator between
/// groups. Each row's tag is its `StyleChoice.value`; a pick saves both
/// settings through `ConfigManager.applyStyleChoice`. The screens place this
/// value as it is, so the rows a test reads from it are the rows drawn.
struct StyleChoicePicker: View {
    @ObservedObject var configManager: ConfigManager
    let groups: [[StyleChoice]]
    var hidesLabel = false

    var body: some View {
        let picker = Picker(SettingsCatalog.Key.announcementStyle.label(), selection: Binding(
            get: { StyleChoice(config: configManager.config).value },
            set: { configManager.applyStyleChoice($0) }
        )) {
            ForEach(Array(groups.enumerated()), id: \.offset) { index, group in
                if index > 0 { Divider() }
                ForEach(group, id: \.value) { Text($0.label).tag($0.value) }
            }
        }
        .accessibilityHint("How a coding agent's reply is worded before it is spoken, and which model rewords it")
        if hidesLabel {
            picker.labelsHidden().fixedSize().accessibilityLabel("Announcement style")
        } else {
            picker
        }
    }
}
