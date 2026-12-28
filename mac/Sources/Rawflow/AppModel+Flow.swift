// SPDX-License-Identifier: GPL-3.0-or-later
// Where each trip stands (S13 §3.8) for the step bar and the buttons that lead on, and where those go. The core decides
// the next step (`library_trip_status`); this keeps its last answer and asks again after anything that can change it.
import AppKit
import Foundation
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class FlowModel {
    @ObservationIgnored unowned let app: AppModel

    init(app: AppModel) { self.app = app }

    /// What a view reads again for: another trip, or something changed.
    struct Ask: Hashable {
        let trip: TripStatusReq
        let turn: Int
    }

    private var known: [TripStatusReq: (status: TripStatus, turn: Int)] = [:]
    private(set) var errors: [TripStatusReq: String] = [:]
    /// Goes up when a status may have changed; the bar on screen then reads its own again.
    private(set) var turn = 0
    @ObservationIgnored private var soon: Task<Void, Never>?

    /// The last answer, maybe from before the last change: for the bar, which keeps it until the new one is there.
    func status(_ trip: TripStatusReq) -> TripStatus? { known[trip].map { app.seen($0.status) } }

    /// The answer only when nothing changed since: for the line after a job, which must not offer the step just done.
    func fresh(_ trip: TripStatusReq) -> TripStatus? { known[trip].flatMap { $0.turn == turn ? app.seen($0.status) : nil } }

    func changed() {
        soon?.cancel()
        turn += 1
    }

    /// Edits, marks and photos being read come in bursts, and a status reads the whole trip: once, a second after the last.
    func changedSoon() {
        soon?.cancel()
        soon = Task {
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled { turn += 1 }
        }
    }

    /// Never for neither a folder nor a trip: the core would answer for the newest trip.
    func read(_ trip: TripStatusReq) async {
        guard trip.folder != nil || trip.trip != nil, fresh(trip) == nil, let client = app.client else { return }
        let at = turn
        do {
            let status = try await client.libraryTripStatus(trip)
            guard at >= known[trip]?.turn ?? 0 else { return }
            known[trip] = (status, at)
            errors[trip] = nil
        } catch {
            // The last answer stays, no longer fresh: Back up still needs it to show its job.
            guard !Task.isCancelled, at >= known[trip]?.turn ?? 0 else { return }
            errors[trip] = CardModel.message(error)
        }
    }

    // MARK: Going on

    func open(_ target: FlowButton.Target, _ s: TripStatus) {
        switch target {
        case .step(let step): open(step, s)
        case .exportsFolder:
            if let dir = s.exportsDirs.first { NSWorkspace.shared.open(URL(fileURLWithPath: dir)) }
        }
    }

    func open(_ step: FlowStep, _ s: TripStatus) {
        switch step {
        case .importing: card(.import, s)
        case .cull: card(.cull, s)
        case .freeCard: card(.free, s)
        case .backUp:
            app.backUp.open(TripStatusReq(folder: s.folder, trip: s.folder == nil ? s.trip : nil))
            app.go(.backUp)
        case .edit:
            guard app.view != .edit, let folder = inLibrary(s) else { return }
            if app.folder == folder, !app.itemsLoading { return app.go(.edit) }
            app.folder = folder
            // Edit opens a photo of the list, so the trip's photos come first.
            Task {
                await app.loadItems()
                app.go(.edit)
            }
        case .export:
            guard let folder = inLibrary(s) else { return }
            // The whole trip, not the one photo last clicked nor what a filter shows.
            app.selection.none()
            app.options = app.options.cleared
            app.choose(folder: folder)
            if case .running = app.export.run {} else { app.export.again() }  // a plan, not the last result
            app.go(.export)
        }
    }

    private func card(_ step: CardStep, _ s: TripStatus) {
        if let trip = s.trip, app.card.choose(TripFolder(folder: s.folder, name: trip)) { app.card.step = step }
        app.go(.card)
    }

    private func inLibrary(_ s: TripStatus) -> Int? {
        if s.folder == nil { app.say(.info, "\(s.name) is not in the library. Add its folder first.") }
        return s.folder
    }
}

extension AppModel {
    /// Backing up and clearing the card are shown: the person asked for them, or one of them still runs and can be stopped.
    var backingUpShown: Bool {
        showsBackingUp || backUp.run.running || backups.checkRun.running || backups.restoreRun.running || card.freeRun.running
    }

    /// `status` as the window shows it.
    func seen(_ status: TripStatus) -> TripStatus { backingUpShown ? status : status.withoutBackingUp }

    /// Starts a job and waits for its end; `run` on `model` follows it. The status is stale before the result shows, so
    /// nothing beside it offers a step from before the job. `pick` takes the result out of `JobResult`.
    func runJob<Model: AnyObject, T>(
        _ model: Model, _ run: ReferenceWritableKeyPath<Model, CardRun<T>>,
        begin: (ServeClient) async throws -> JobId,
        pick: (JobResult?) -> T?
    ) async -> T? {
        guard let client else { return nil }
        model[keyPath: run] = .running(nil)
        do {
            let job = try await begin(client)
            model[keyPath: run] = .running(job)
            guard let value = pick(try await client.waitJob(job)) else { throw CardFailure(text: noResult) }
            flow.changed()
            model[keyPath: run] = .done(value)
            return value
        } catch {
            flow.changed()
            model[keyPath: run] = .failed(CardModel.message(error))
            return nil
        }
    }
}
