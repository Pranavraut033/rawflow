// SPDX-License-Identifier: GPL-3.0-or-later
// The app: one main window over `rawflow serve`, and every `keys.json` key as a menu item (S14 §2.13 item 5).
// ⌘ keys are key equivalents; a bare key is shown as menu text only and handled by `.onKeyPress` on the canvas or
// filmstrip. Actions outside this slice keep their items, disabled.
import AppKit
import RawflowKit
import SwiftUI

/// Owns the app model, so quit (⌘Q, the menu, a state card's Quit) can wait for serve's clean exit (S14 §2.9 item 2).
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let app = AppModel()
    private var quitting = false

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !quitting else { return .terminateLater }
        quitting = true
        Task {
            await app.shutdown()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}

@main
struct RawflowApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private var app: AppModel { delegate.app }

    var body: some Scene {
        Window("rawflow", id: "main") {
            RootView(app: app)
        }
        .defaultSize(width: 1280, height: 800)
        .commands {
            CommandGroup(replacing: .undoRedo) { items("Edit", only: ["edit.undo", "edit.redo"]) }
            CommandGroup(after: .pasteboard) { items("Edit", except: ["edit.undo", "edit.redo"]) }
            CommandGroup(after: .toolbar) { items("View") }
            CommandGroup(after: .windowList) { items("Window") }
            CommandGroup(after: .appSettings) { items("rawflow") }
            CommandGroup(after: .help) { items("Help") }
            // An app with one `Window` has no File menu, so the usual placements (.newItem, .importExport) show nothing.
            CommandMenu("File") { items("File") }
            CommandMenu("Photo") {
                items("Photo")
                Button("Suggest a look") { app.menu(EditModel.suggestLook) }.disabled(!app.enabled(EditModel.suggestLook))
                Divider()
                VersionsMenu(app: app)
            }
            if app.perf != nil {
                // `--perf` only (S14 §4): Exposure at 120 changes a second for 3 s, through the drag path.
                CommandMenu("Perf") {
                    Button("Sweep Exposure (3 s)") { Task { await app.edit.sweep() } }
                        .disabled(app.phase != .ready || app.edit.current == nil || app.edit.sweeping)
                }
            }
        }
    }

    @ViewBuilder
    private func items(_ menu: String, only: Set<String>? = nil, except: Set<String> = []) -> some View {
        let rows = (app.router?.menuItems ?? []).filter {
            $0.menu == menu && (only?.contains($0.action) ?? true) && !except.contains($0.action)
        }
        ForEach(rows, id: \.action) { item in
            let title = item.keyEquivalent == nil ? "\(item.label)  \(item.shown.joined(separator: " "))" : item.label
            let button = Button(title) { app.menu(item.action) }
                .disabled(!app.enabled(item.action))
            if let combo = item.keyEquivalent, let key = Self.equivalent(combo) {
                button.keyboardShortcut(key, modifiers: Self.modifiers(combo))
            } else {
                button
            }
        }
    }

    private static func equivalent(_ combo: KeyCombo) -> KeyEquivalent? {
        guard combo.key.count == 1, let c = combo.key.lowercased().first else { return nil }
        return KeyEquivalent(c)
    }

    private static func modifiers(_ combo: KeyCombo) -> EventModifiers {
        var m: EventModifiers = []
        if combo.command { m.insert(.command) }
        if combo.shift { m.insert(.shift) }
        if combo.option { m.insert(.option) }
        return m
    }
}
