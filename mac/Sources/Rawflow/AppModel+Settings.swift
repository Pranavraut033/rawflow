// SPDX-License-Identifier: GPL-3.0-or-later
// Settings' state and calls to serve (Tauri `views/Settings.tsx`): a change applies at once, an error shows by its
// control and the old value stays. The theme and learning mode are the app's own (`AppModel.themeSetting`,
// `learningMode`); the panel's Show everything and Reset layout are the Edit model's `panelChange`.
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class SettingsModel {
    /// Theme ids as the core stores them, with their labels.
    static let themes = [("system", "System"), ("light", "Light"), ("dark", "Dark"), ("high-contrast", "High contrast")]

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
        Task {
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

    func setTheme(_ id: String) {
        let old = app.themeSetting
        guard id != old else { return }
        app.themeSetting = id
        save("theme", .string(id)) { self.app.themeSetting = old }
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
