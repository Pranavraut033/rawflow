// SPDX-License-Identifier: GPL-3.0-or-later
// Settings' state and calls to serve (Tauri `views/Settings.tsx`): a change applies at once, an error shows by its
// control and the old value stays. The theme and learning mode are the app's own (`AppModel.themeSetting`,
// `learningMode`); the panel's Show everything and Reset layout are the Edit model's `panelChange`. The copies of the
// library and going back to one are here too.
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class SettingsModel {
    /// Theme ids as the core stores them, with their labels.
    static let themes = [("system", "Same as Mac"), ("light", "Light"), ("dark", "Dark"), ("high-contrast", "High contrast")]

    var paired = false
    var author = "Me"
    var paths: AppPaths?
    var errors: [String: String] = [:]
    /// The settings could not be read: why.
    private(set) var failed: String?
    private(set) var reading = true
    /// The setting just stored; it clears itself after 2 s.
    private(set) var saved: String?
    /// Failed saves of the author name: the view shakes the field when it goes up.
    private(set) var authorTries = 0
    private var storedAuthor = "Me"
    @ObservationIgnored private var savedTask: Task<Void, Never>?
    /// Saves go one after the other: the core answers requests side by side, and the last choice must be the one kept.
    @ObservationIgnored private var saving: Task<Void, Never>?
    let app: AppModel

    init(app: AppModel) { self.app = app }

    func load() async {
        defer { reading = false }
        guard let client = app.client else { return }
        failed = nil
        do {
            let all = try await client.settingsGet()
            if case .bool(let on)? = all["show_paired_jpegs"] { paired = on }
            if case .string(let name)? = all["author_name"] { author = name }
            storedAuthor = author
            paths = try await client.appPaths()
        } catch {
            failed = PresetsModel.errorText(error)
        }
    }

    /// Stores `value`. The control shows the new value at once; on an error, which shows by `key`, `undo` takes it back.
    private func save(_ key: String, _ value: JSON, undo: @escaping () -> Void) {
        errors[key] = nil
        guard let client = app.client else { return undo() }
        let before = saving
        saving = Task {
            await before?.value
            do {
                try await client.settingsSet(SettingsSetReq(key: key, value: value))
                confirm(key)
            } catch {
                undo()
                errors[key] = PresetsModel.errorText(error)
            }
        }
    }

    private func confirm(_ key: String) {
        saved = key
        savedTask?.cancel()
        savedTask = Task {
            try? await Task.sleep(for: .seconds(2))
            if !Task.isCancelled { saved = nil }
        }
    }

    // MARK: Library copies (S04 items 35-38)

    /// Newest first; nil until they were read once.
    private(set) var copies: [LibraryCopy]?
    private(set) var copiesFailed: String?
    /// The copy the person is asked about, with what the library has now.
    var plan: CopyPlan?
    /// The copy whose plan is being read.
    private(set) var planning: String?

    /// Again after every job: the day's copy may have been made meanwhile.
    func loadCopies() async {
        guard let client = app.client else { return }
        do {
            copies = try await client.libraryCopies()
            copiesFailed = nil
        } catch {
            if !Task.isCancelled { copiesFailed = AppModel.errorText(error) }
        }
    }

    /// "Restore…": reads what it would do. Nothing changes yet.
    func askRestore(_ copy: LibraryCopy) async {
        guard planning == nil, let client = app.client else { return }
        planning = copy.id
        defer { planning = nil }
        do {
            plan = try await client.libraryCopyPlan(LibraryCopyReq(id: copy.id))
        } catch {
            app.say(.error, AppModel.errorText(error))
        }
    }

    func setTheme(_ id: String) {
        let old = app.themeSetting
        guard id != old else { return }
        app.themeSetting = id
        save("theme", .string(id)) { self.app.themeSetting = old }
    }

    func setImportStyle(_ style: ImportPageStyle) {
        let old = app.importStyle
        guard style != old else { return }
        app.importStyle = style
        save("import_style", .string(style.rawValue)) { self.app.importStyle = old }
    }

    func setBackingUp(_ on: Bool) {
        app.showsBackingUp = on
        // A result of clearing the card that was read already goes too.
        if !on, !app.card.freeRun.running { app.card.newFreePlan() }
        save("show_backup", .bool(on)) { self.app.showsBackingUp = !on }
    }

    func setPaired(_ on: Bool) {
        paired = on
        save("show_paired_jpegs", .bool(on)) { self.paired = !on }
    }

    /// `author` is the field's text; it is stored when the field is left. A refused name stays in the field.
    func saveAuthor() {
        guard author != storedAuthor else { return errors["author_name"] = nil }
        let old = storedAuthor
        storedAuthor = author
        save("author_name", .string(author)) {
            self.storedAuthor = old
            self.authorTries += 1
        }
    }

    func setLearning(_ on: Bool) {
        errors["learning_mode"] = nil
        app.learningMode = on
        Task {
            if let why = await app.setLearningMode(on) {
                app.learningMode = !on
                errors["learning_mode"] = why
            } else {
                confirm("learning_mode")
            }
        }
    }
}

extension AppModel {
    /// A link from another page: the tab of `row`, with the row lit.
    func openSettings(_ row: SettingsRow) {
        (settingsTab, settingsRow) = (row.tab, row)
        go(.settings)
    }

    /// The day's copy of the library, in the background; the core skips it when nothing changed. Asked once a day, also
    /// while the app stays open. A failure is said, and nothing else waits for it.
    func copyLibrary() {
        guard let client, copyAsked.map({ !Calendar.current.isDateInToday($0) }) ?? true else { return }
        copyAsked = .now
        Task {
            do {
                try await client.waitJob(try await client.libraryCopyDaily())
            } catch ServeError.ipc(let err) {
                say(.warning, err.message)
            } catch {}  // the engine stopped: its own card says so
        }
    }

    /// Goes back to `copy` (S04 item 38): what waits is saved first, so the core's copy of the library as it is now has
    /// it; then everything shown is read again.
    func restoreLibrary(_ copy: LibraryCopy) async {
        guard phase == .ready, let client else { return }
        phase = .loading("Restoring your library…")
        await saving?.value
        _ = await edit.infoSaving?.value
        await quick.settle()
        await edit.stepsEnded()
        await edit.flush()
        var (done, failure): (CopyRestored?, String?) = (nil, nil)
        if edit.uncommitted {
            failure = "The last change to the open photo is not saved yet, so nothing was restored. Try again."
        } else {
            do {
                let job = try await client.libraryCopyRestore(LibraryCopyReq(id: copy.id))
                if case .libraryCopyRestore(let v)? = try await client.waitJob(job) { done = v }
            } catch {
                failure = Self.errorText(error)
            }
        }
        // The engine stopped meanwhile: its own card shows, and Restart opens the library there is.
        guard case .loading = phase else { return }
        if let failure {
            phase = .ready
            return say(.error, failure)
        }
        forgetLibrary()
        await openUp(client)
        // Also when a start card shows first: the toast waits behind it, and nothing else says where a damaged library went.
        say(.success, CopyWords.restored(copy, damaged: done?.damaged))
    }
}
