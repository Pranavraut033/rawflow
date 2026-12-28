// SPDX-License-Identifier: GPL-3.0-or-later
// Settings' Extras: the models rawflow can download (`models_status`), one download at a time, and removing one. It
// lives as long as the app, so a download goes on when Settings is left. Nothing downloads without a click.
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class ExtrasModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    /// In the core's order; nil until read once.
    private(set) var models: [ModelInfo]?
    private(set) var failed: String?

    func load() async {
        guard let client = app.client else { return }
        do {
            models = try await client.modelsStatus()
            failed = nil
        } catch {
            if !Task.isCancelled { failed = AppModel.errorText(error) }
        }
    }

    // MARK: Downloading

    private(set) var run = CardRun<ModelInfo>.idle
    /// The model `run` is about, also after it failed.
    private(set) var asked: String?
    /// Cancel was asked and the download is stopping.
    private(set) var stopping = false

    func download(_ model: ModelInfo) async {
        guard !run.running else { return }
        (asked, stopping) = (model.id, false)
        let end = await app.runJob(self, \.run) {
            let job = try await $0.modelFetch(ModelReq(id: model.id))
            if stopping { app.cancel(job) }  // Cancel came before the job had its id
            return job
        } pick: {
            if case .modelFetch(let v)? = $0 { v } else { nil }
        }
        if let end {
            run = .idle  // the row says how the model is now
            show(end)
            if end.state == .installed {
                await changed(end)
                app.say(.success, "\(end.name) is ready to use.")
            }
        } else if let now = try? await app.client?.modelsStatus(), let it = now.first(where: { $0.id == model.id }),
            it.state != .notInstalled
        {
            // Another rawflow is at it, or was first: that is how the model is, not a failure.
            (models, run) = (now, .idle)
            if it.state == .installed { await changed(it) }
        } else if app.view != .settings || app.settingsTab != .extras {
            app.say(
                .error, "\(model.name) was not downloaded. \(run.error ?? "")",
                action: KitAction("Show") { self.app.openSettings(.extra(model.id)) })
        }
    }

    func stop() {
        stopping = true
        if let job = run.job { app.cancel(job) }
    }

    // MARK: Removing

    /// The model the person is asked about.
    var leaving: ModelInfo?
    private(set) var removing: String?

    /// What removing it means.
    static func sentence(_ model: ModelInfo) -> String {
        (model.id == "subject"
            ? "Photos that use Subject light or a People mask are shown without it and cannot be exported until you download this again. "
            : "What needs it stops working until you download it again. ")
            + "It frees \(Navigation.megabytes(model.bytes)) MB."
    }

    func remove(_ model: ModelInfo) async {
        guard removing == nil, let client = app.client else { return }
        removing = model.id
        defer { removing = nil }
        do {
            show(try await client.modelRemove(ModelReq(id: model.id)))
            await changed(model)
        } catch {
            app.say(.error, AppModel.errorText(error))
        }
    }

    private func show(_ model: ModelInfo) {
        if let i = models?.firstIndex(where: { $0.id == model.id }) { models?[i] = model }
    }

    /// What reads a model's state once hears of the change; scenes and animals are looked for on every use.
    private func changed(_ model: ModelInfo) async {
        if model.id == "subject" { await app.edit.subjectModelChanged() }
    }
}
