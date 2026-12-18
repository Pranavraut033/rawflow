// SPDX-License-Identifier: GPL-3.0-or-later
// The Settings view model on a FakeTransport: one change is one `settings_set`, and it applies when the core accepts.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

@MainActor
@Test
func changing_one_setting_sends_exactly_one_settings_write() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = SettingsModel(app: app)

    model.setPaired(true)
    let req = try await answer(pipe, client, .settingsSet, "null")
    guard case .object(let o) = req else { Issue.record("settings_set request is not an object"); return }
    #expect(o["key"] == .string("show_paired_jpegs") && o["value"] == .bool(true))
    await until("paired applied") { model.paired }
    #expect(pipe.sentCount == 1)
}
