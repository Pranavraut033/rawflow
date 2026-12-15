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
    let app: AppModel

    init(app: AppModel) { self.app = app }

    func load() async {
        guard let client = app.client else { return }
        if let all = try? await client.settingsGet() {
            if case .bool(let on)? = all["show_paired_jpegs"] { paired = on }
            if case .string(let name)? = all["author_name"] { author = name }
        }
        paths = try? await client.appPaths()
    }

    /// Stores `value`; the error, if any, shows by `key` and `onSaved` does not run.
    private func save(_ key: String, _ value: JSON, onSaved: @escaping () -> Void) {
        errors[key] = nil
        guard let client = app.client else { return }
        Task {
            do {
                try await client.settingsSet(SettingsSetReq(key: key, value: value))
                onSaved()
            } catch ServeError.ipc(let err) {
                errors[key] = err.message
            } catch {
                errors[key] = String(describing: error)
            }
        }
    }

    func setTheme(_ id: String) { save("theme", .string(id)) { self.app.themeSetting = id } }
    func setPaired(_ on: Bool) { save("show_paired_jpegs", .bool(on)) { self.paired = on } }
    /// `author` is the field's text; it is stored when the field is left.
    func saveAuthor() { save("author_name", .string(author)) {} }

    func setLearning(_ on: Bool) {
        errors["learning_mode"] = nil
        Task { errors["learning_mode"] = await app.setLearningMode(on) }
    }
}
