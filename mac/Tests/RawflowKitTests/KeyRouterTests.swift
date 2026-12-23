// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A18: KeyRouter over app/src/keys.json.
import Foundation
import Testing

@testable import RawflowKit

@Test
func s14_a18_keys_ignored_in_text_fields() throws {
    var router = try KeyRouter(repoFile("app/src/keys.json"))
    let t0 = ContinuousClock.now
    // Presses far apart in time, so the same-press rule does not merge them.
    var tick = 0
    func later() -> ContinuousClock.Instant {
        tick += 1
        return t0 + .seconds(tick)
    }
    func route(_ press: KeyCombo, _ focus: KeyFocus, modal: Bool = false) -> String? {
        router.route(press, focus: focus, modalOpen: modal, at: later())?.action
    }
    func menu(
        _ action: String, focus: KeyFocus = .canvas, modal: Bool = false, at: ContinuousClock.Instant
    ) -> MenuRoute {
        router.menu(action, focus: focus, modalOpen: modal, at: at)
    }
    let z = KeyCombo(key: "Z")
    let cmdZ = KeyCombo(key: "z", command: true)

    // Z: nothing in a text field, fit ↔ 1:1 on the canvas.
    #expect(route(z, .textField) == nil)
    #expect(route(z, .canvas) == "view.zoom_toggle")
    // Bare keys act only on the canvas or filmstrip; a slider keeps its arrows and Backspace.
    #expect(route(z, .other) == nil)
    #expect(route(KeyCombo(key: "ArrowLeft"), .other) == nil)
    #expect(route(KeyCombo(key: "ArrowRight", shift: true), .other) == nil)
    #expect(route(KeyCombo(key: "Backspace"), .other) == nil)
    #expect(route(KeyCombo(key: "ArrowLeft"), .filmstrip) == "photo.prev")
    #expect(route(KeyCombo(key: "P"), .grid) == "photo.pick")
    let rate = router.route(KeyCombo(key: "3"), focus: .canvas, modalOpen: false, at: later())
    #expect(rate == KeyHit(action: "photo.rate", key: "3"))
    #expect(route(KeyCombo(key: "?", shift: true), .canvas) == "help.shortcuts")
    #expect(route(KeyCombo(key: "ArrowUp", option: true), .canvas) == "view.pan")

    // ⌘Z, ⇧⌘Z, ⌘A, ⌘C, ⌘V and ⌘X stay with a text field; other ⌘ keys still act there.
    for key in ["z", "a", "c", "v", "x"] {
        #expect(route(KeyCombo(key: key, command: true), .textField) == nil, "⌘\(key)")
    }
    #expect(route(KeyCombo(key: "z", command: true, shift: true), .textField) == nil)
    #expect(route(cmdZ, .canvas) == "edit.undo")
    #expect(route(KeyCombo(key: "z", command: true, shift: true), .other) == "edit.redo")
    #expect(route(KeyCombo(key: "e", command: true), .textField) == "go.export")
    // ⌘ keys are menu key equivalents, so they also arrive by the menu: there a text field keeps the same ones, and
    // the menu gives it the field's own edit (or nothing, for a shifted key the field has no edit for).
    let kept: [(String, MenuRoute)] = [
        ("edit.undo", .toField(.undo)), ("edit.redo", .toField(.redo)), ("select.all", .toField(.selectAll)),
        ("select.none", .ignore), ("edit.copy", .toField(.copy)), ("edit.paste", .toField(.paste)),
        ("edit.paste_picker", .ignore),
    ]
    for (action, route) in kept {
        #expect(menu(action, focus: .textField, at: later()) == route, "\(action)")
        #expect(menu(action, focus: .other, at: later()) == .run, "\(action)")
    }
    #expect(menu("go.export", focus: .textField, at: later()) == .run)
    // A press given to the field is not a same-press run: the app's own ⌘Z right after it still runs.
    let f = later()
    #expect(menu("edit.undo", focus: .textField, at: f) == .toField(.undo))
    #expect(router.route(cmdZ, focus: .canvas, modalOpen: false, at: f + .milliseconds(10))?.action == "edit.undo")
    // ⌃ combinations are the app's only when the table has them: ⌃1 to ⌃5, from anywhere but a text field.
    #expect(route(KeyCombo(key: "z", command: true, control: true), .canvas) == nil)
    #expect(route(KeyCombo(key: "z", control: true), .canvas) == nil)
    #expect(route(KeyCombo(key: "2", command: true, control: true), .canvas) == nil)
    for focus in [KeyFocus.canvas, .filmstrip, .other] {
        #expect(route(KeyCombo(key: "2", control: true), focus) == "version.open_2")
    }
    #expect(route(KeyCombo(key: "2", control: true), .textField) == nil)
    #expect(route(KeyCombo(key: "2", control: true), .canvas, modal: true) == nil)

    // Nothing fires while a modal is open, by key or by menu.
    #expect(route(z, .canvas, modal: true) == nil)
    #expect(route(cmdZ, .canvas, modal: true) == nil)
    #expect(menu("edit.undo", modal: true, at: later()) == .ignore)
    #expect(menu("edit.undo", focus: .textField, modal: true, at: later()) == .ignore)

    // A key and its menu item within 100 ms run once, in either order.
    let k = later()
    #expect(router.route(cmdZ, focus: .canvas, modalOpen: false, at: k)?.action == "edit.undo")
    #expect(menu("edit.undo", at: k + .milliseconds(50)) == .ignore)
    let m = later()
    #expect(menu("edit.redo", at: m) == .run)
    let shiftCmdZ = KeyCombo(key: "z", command: true, shift: true)
    #expect(router.route(shiftCmdZ, focus: .canvas, modalOpen: false, at: m + .milliseconds(99)) == nil)
    // Past 100 ms they are two presses.
    let n = later()
    #expect(router.route(cmdZ, focus: .canvas, modalOpen: false, at: n) != nil)
    #expect(menu("edit.undo", at: n + .milliseconds(150)) == .run)

    // No key is a system one: ⌘Q, ⌘W, ⌘H, ⌘M, ⌘Tab or ⌘Space.
    let reserved: Set<String> = ["q", "w", "h", "m", "Tab", "Space", " "]
    for row in router.rows {
        for key in row.keys {
            let combo = KeyCombo(parsing: key)
            #expect(!(combo.command && reserved.contains(combo.key)), "\(row.action) \(key)")
        }
    }

    // No bare key is a key equivalent; every ⌘ row is, and that agrees with keys.json's `accelerator`.
    let items = router.menuItems
    #expect(items.count == router.rows.count)
    for (item, row) in zip(items, router.rows) {
        if let equivalent = item.keyEquivalent { #expect(equivalent.command, "\(row.action)") }
        #expect((item.keyEquivalent != nil) == row.accelerator, "\(row.action)")
    }
}

@Test
func crop_mode_routes_escape_and_enter() throws {
    var router = try KeyRouter(repoFile("app/src/keys.json"))
    let t0 = ContinuousClock.now
    var tick = 0
    func later() -> ContinuousClock.Instant {
        tick += 1
        return t0 + .seconds(tick)
    }

    let esc = KeyCombo(key: "Escape")
    let enter = KeyCombo(key: "Enter")

    // Outside crop mode: Escape is unhandled, Enter on grid stays photo.open.
    #expect(router.route(esc, focus: .canvas, modalOpen: false, cropping: false, at: later()) == nil)
    #expect(router.route(enter, focus: .grid, modalOpen: false, cropping: false, at: later())?.action == "photo.open")

    // Inside crop mode: bare Escape cancels and bare Enter confirms from canvas or other controls.
    #expect(
        router.route(esc, focus: .canvas, modalOpen: false, cropping: true, at: later())
            == KeyHit(action: KeyRouter.cropCancel, key: "Escape"))
    #expect(
        router.route(esc, focus: .other, modalOpen: false, cropping: true, at: later())
            == KeyHit(action: KeyRouter.cropCancel, key: "Escape"))
    #expect(
        router.route(enter, focus: .canvas, modalOpen: false, cropping: true, at: later())
            == KeyHit(action: KeyRouter.cropConfirm, key: "Enter"))
    #expect(
        router.route(enter, focus: .other, modalOpen: false, cropping: true, at: later())
            == KeyHit(action: KeyRouter.cropConfirm, key: "Enter"))

    // Text fields, modals and modified keys are not stolen by crop confirm/cancel.
    #expect(router.route(esc, focus: .textField, modalOpen: false, cropping: true, at: later()) == nil)
    #expect(router.route(enter, focus: .textField, modalOpen: false, cropping: true, at: later()) == nil)
    #expect(router.route(esc, focus: .canvas, modalOpen: true, cropping: true, at: later()) == nil)
    #expect(router.route(enter, focus: .canvas, modalOpen: true, cropping: true, at: later()) == nil)
    #expect(router.route(KeyCombo(key: "Escape", command: true), focus: .canvas, modalOpen: false, cropping: true, at: later()) == nil)
    #expect(router.route(KeyCombo(key: "Enter", shift: true), focus: .canvas, modalOpen: false, cropping: true, at: later()) == nil)
}
