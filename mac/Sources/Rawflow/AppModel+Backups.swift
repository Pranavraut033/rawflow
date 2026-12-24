// SPDX-License-Identifier: GPL-3.0-or-later
// Backups' calls to serve (S10 §2.7, S13 §3.10 and §3.11): the list of past backups, checking them, and the restore,
// which goes only plan, then confirm, then apply with the plan's id. The state lives here, not in the view, so a job
// and its result survive leaving Backups. What can be restored and what was kept are the core's answers.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class BackupsModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    // MARK: The list

    /// Newest first; nil until it was read once.
    private(set) var runs: [BackupRun]?
    /// Why the list could not be read; the last one stays.
    private(set) var failed: String?
    @ObservationIgnored private var reads = 0

    /// Read each time the view or the window comes to the front: a drive may have been connected since.
    func load() async {
        guard let client = app.client else { return }
        reads += 1
        let at = reads
        do {
            let read = try await client.backupRuns()
            guard at == reads else { return }
            runs = read
            failed = nil
        } catch {
            if at == reads, !Task.isCancelled { failed = CardModel.message(error) }
        }
    }

    // MARK: Check

    var checkRun = CardRun<[BackupRun]>.idle
    /// The trip being checked; nil for all.
    private(set) var checking: String?
    /// Cancel was asked: the core's answer does not say that it stopped early.
    @ObservationIgnored private var stopped = false

    /// Reads every file of `run`, or of all backups, again.
    func check(_ run: BackupRun? = nil) async {
        guard !checkRun.running else { return }
        checking = run?.trip
        stopped = false
        let found = await app.runJob(self, \.checkRun) {
            try await $0.backupCheck(BackupCheckReq(runs: run.map { [$0.id] } ?? []))
        } pick: {
            if case .backupCheck(let v)? = $0 { v } else { nil }
        }
        if let found {
            let result = BackupWords.checked(found)
            if stopped {
                app.say(.info, "Check stopped. What it had finished is shown.")
            } else {
                app.say(result.fine ? .success : .warning, result.text)
            }
        } else if let why = checkRun.error {
            app.say(.error, why, action: KitAction("Try again") { Task { await self.check(run) } })
        }
        await load()  // the whole list: a damaged copy marks every backup that holds it
    }

    func cancelCheck() {
        stopped = true
        if let job = checkRun.job { app.cancel(job) }
    }

    // MARK: Restore

    /// The backup whose plan is being read.
    private(set) var planning: Int?
    /// The plan the sheet asks about.
    var plan: RestorePlan?
    var restoreRun = CardRun<RestoreReport>.idle
    private(set) var restoring = ""

    /// "Restore…": a folder, then the plan. Nothing is copied yet.
    func restore(_ run: BackupRun) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "Choose"
        panel.message = "Choose the folder to restore \(run.trip) into."
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        Task { await readPlan(run, into: path) }
    }

    private func readPlan(_ run: BackupRun, into target: String) async {
        guard planning == nil, let client = app.client else { return }
        planning = run.id
        defer { planning = nil }
        do {
            plan = try await client.backupRestorePlan(BackupRestorePlanReq(run: run.id, target: target))
        } catch {
            app.say(
                .error, CardModel.message(error), action: KitAction("Choose a folder…") { self.restore(run) })
        }
    }

    /// The plan the person just confirmed, or the same one again after a failure: the core then does only the rest.
    func apply(_ planId: String, trip: String) async {
        guard !restoreRun.running else { return }
        plan = nil
        restoring = trip
        let report = await app.runJob(self, \.restoreRun) {
            try await $0.backupRestoreApply(BackupRestoreApplyReq(planId: planId))
        } pick: {
            if case .backupRestore(let v)? = $0 { v } else { nil }
        }
        guard let report else {
            if let why = restoreRun.error {
                app.say(.error, why, action: KitAction("Try again") { Task { await self.apply(planId, trip: trip) } })
            }
            return
        }
        // In Backups the result shows in its place.
        guard app.view != .backups else { return }
        app.say(
            report.cancelled ? .info : report.failed.isEmpty ? .success : .warning, BackupWords.restored(report),
            action: report.folder.map { id in KitAction("Show in Library") { self.app.card.openInLibrary(id) } })
    }

    func cancelRestore() { if let job = restoreRun.job { app.cancel(job) } }

    /// The result shown in the view has been read.
    func dismissResult() { restoreRun = .idle }
}
