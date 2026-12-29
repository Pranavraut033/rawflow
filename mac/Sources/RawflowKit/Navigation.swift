// SPDX-License-Identifier: GPL-3.0-or-later
// Which view the window shows, and where Back goes (S10 §2.7): to the view before, as in a browser.
import RawflowProtocol

public enum AppView: String, CaseIterable, Sendable {
    case library, edit, card, export, presets, settings
    /// The past backups.
    case backups
    /// Backing up one trip.
    case backUp

    /// The view's help line when nothing else is shown (Tauri `App.tsx` `HELP`).
    public var help: String {
        switch self {
        case .library: "Arrow keys move · Enter or E opens Edit"
        case .edit: "Press and hold the photo to see it before your edits · double-click to zoom · ← → next photo · G opens the grid"
        case .export: "Esc goes back"
        case .settings: "Changes apply at once · Esc goes back"
        case .card: "Esc goes back · ⌘O chooses the card folder · Cull: ← → move, Space tick, P keep, X reject, U clear"
        case .presets: "⌘F finds a preset · Esc goes back"
        case .backups: "Check reads every copy again · Restore never changes the backup · Esc goes back"
        case .backUp: "Copies are checked against the originals · Esc goes back"
        }
    }
}

public struct Navigation: Equatable, Sendable {
    public private(set) var view: AppView
    /// The views before this one, the last one at the end. Each is in it once, so going to and fro does not pile up.
    private var history: [AppView] = []

    public init(view: AppView) { self.view = view }

    public mutating func go(_ next: AppView) {
        guard next != view else { return }
        history.removeAll { $0 == next }
        history.append(view)
        view = next
    }

    public var canGoBack: Bool { !history.isEmpty }

    /// Esc goes back too, except in Library and Edit: there it belongs to the selection, the crop and the panel.
    public var escGoesBack: Bool { canGoBack && view != .library && view != .edit }

    /// Back no longer leads to `views`.
    public mutating func forget(_ views: Set<AppView>) { history.removeAll(where: views.contains) }

    public mutating func back() {
        if let last = history.popLast() { view = last }
    }

    /// The jobs the window's toolbar shows with Cancel: reading a folder, and any other long job while the view that shows
    /// its progress is not open. Batches report in their own view.
    public static func tray(_ jobs: [JobId: JobProgress], view: AppView) -> [(label: String, progress: JobProgress)] {
        jobs.values.sorted { $0.job < $1.job }.compactMap { p in
            let (label, home): (String, AppView?) =
                switch p.kind {
                case .scan, .hashPending: ("Reading folder…", nil)
                case .cardImport, .cardImportTrips: ("Importing…", .card)
                case .cardCull: ("Looking at photos…", .card)
                case .cardFree: ("Freeing the card…", .card)
                case .cardBackup: ("Backing up…", .backUp)
                case .backupCheck: ("Checking backups…", .backups)
                case .backupRestore: ("Restoring…", .backups)
                case .exportRun: ("Exporting…", .export)
                case .cloudAlbum: ("Adding to Google Photos…", .export)
                case .modelFetch: ("Downloading…", .settings)
                default: ("", view)
                }
            return home == view ? nil : (label, p)
        }
    }

    /// How far a job is: "3 of 40", and for a download, which counts bytes, "40 of 176 MB". `done` stands in for the
    /// job's own.
    public static func count(_ p: JobProgress, done: Int? = nil) -> String {
        let now = done ?? p.done
        return p.kind == .modelFetch ? "\(megabytes(now)) of \(megabytes(p.total)) MB" : "\(now) of \(p.total)"
    }

    /// Whole megabytes, as download sizes are given.
    public static func megabytes(_ bytes: Int) -> Int { (bytes + 500_000) / 1_000_000 }
}
