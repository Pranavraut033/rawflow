// SPDX-License-Identifier: GPL-3.0-or-later
// Which view the window shows, and where Back goes (S10 §2.7, Tauri `state/app.tsx` `setView`/`back`): Library and
// Edit are the workspaces; Card, Export, Presets and Settings open over them and Back returns to the last workspace.
import RawflowProtocol

public enum AppView: String, CaseIterable, Sendable {
    case library, edit, card, export, presets, settings

    /// The view's help line when nothing else is shown (Tauri `App.tsx` `HELP`).
    public var help: String {
        switch self {
        case .library: "Arrow keys move · Enter or E opens Edit"
        case .edit: "← → change photo in the filmstrip · double-click or Backspace resets the slider · G opens the grid"
        case .export: "Esc goes back"
        case .settings: "Changes apply at once · Esc goes back"
        case .card: "Esc goes back · ⌘O chooses the card folder · Cull: ← → move, Space tick, P keep, X reject, U clear"
        case .presets: "⌘F finds a preset · Esc goes back"
        }
    }
}

public struct Navigation: Equatable, Sendable {
    public private(set) var view: AppView
    /// The workspace Back returns to.
    public private(set) var origin: AppView = .library

    public init(view: AppView) { self.view = view }

    public mutating func go(_ next: AppView) {
        if (view == .library || view == .edit) && next != view { origin = view }
        view = next
    }

    public var canGoBack: Bool { view != .library && view != .edit }

    public mutating func back() {
        if canGoBack { view = origin }
    }

    /// The jobs the window's toolbar shows with Cancel (Tauri `App.tsx`): reading a folder, and a card job while the
    /// Card view is not open (Card shows its own). Other jobs report in their own view.
    public static func tray(_ jobs: [JobId: JobProgress], view: AppView) -> [(label: String, progress: JobProgress)] {
        jobs.values.sorted { $0.job < $1.job }.compactMap { p in
            switch p.kind {
            case .scan, .hashPending: ("Reading folder…", p)
            case .cardBackup, .cardCull, .cardFree, .cardImport, .cardImportTrips: view == .card ? nil : ("Card…", p)
            default: nil
            }
        }
    }
}
