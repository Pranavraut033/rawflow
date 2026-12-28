// SPDX-License-Identifier: GPL-3.0-or-later
// The Settings view model on a FakeTransport: one change is one `settings_set`, and it applies when the core accepts.
import AppKit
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

@MainActor
@Test
func the_import_page_and_backing_up_are_kept_and_a_refusal_takes_them_back() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = SettingsModel(app: app)
    #expect(app.importStyle == .cupboard && !app.backingUpShown)

    model.setImportStyle(.lightTable)
    model.setBackingUp(true)
    let style = try await answer(pipe, client, .settingsSet, "null")
    #expect(style["key"] == .string("import_style") && style["value"] == .string("light_table"))
    let sent = try #require(await pipe.nextSent())
    #expect(sent.req["key"] == .string("show_backup") && sent.req["value"] == .bool(true) && app.backingUpShown)
    await client.receive(Serve.err(sent.id, "E_INTERNAL", "The disk is full."))
    await until("taken back") { !app.showsBackingUp }
    #expect(model.errors["show_backup"] == "The disk is full." && app.importStyle == .lightTable)
}

@MainActor
@Test
func hiding_backups_takes_them_out_of_back_but_not_while_one_runs() async throws {
    let (app, _, _, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    _ = NSApplication.shared  // `go` asks it for the current event
    app.showsBackingUp = true
    app.go(.backups)
    app.go(.settings)
    app.showsBackingUp = false
    app.card.freeRun = .running(4)
    app.forgetBackingUp()
    #expect(app.backingUpShown)
    app.card.freeRun = .idle
    app.forgetBackingUp()
    app.back()
    #expect(!app.backingUpShown && app.view == .library)
}
