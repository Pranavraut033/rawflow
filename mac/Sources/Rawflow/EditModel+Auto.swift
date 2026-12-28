// SPDX-License-Identifier: GPL-3.0-or-later
// Auto in its three sizes with its list and badges (S15 §3.4), and "Which do you prefer?" (S15 §4). What Auto measures,
// its words and which values it replaces are the core's.
import AppKit
import Observation
import RawflowKit
import RawflowProtocol

/// What the last Auto did to the open photo. The list shows while the photo has one of the edits in `steps`: an undo past
/// it hides it, a redo brings it back, and any other change ends it (`EditModel.autoDocChanged`).
struct AutoList {
    let hash: String
    let parts: [AutoPart]
    /// The edit after Auto, then after each "Take back", with the parts taken back by then.
    var steps: [(doc: JSON, back: Set<AutoPartId>)]
    var at: Int? = 0
    /// A click started it: only then its rows arrive one after another.
    var clicked: Bool
    /// Auto was pressed again and found nothing more to do.
    var again = false

    var back: Set<AutoPartId> { at.map { steps[$0].back } ?? [] }
}

extension EditModel {
    /// The list of the open photo, while it is true.
    var autoShown: AutoList? { autoList.flatMap { $0.hash == hash && $0.at != nil ? $0 : nil } }

    /// Light and noise by themselves, the Light and Detail headings' Auto.
    func autoLight() { autoFix(.light) }
    func autoNoise() { autoFix(.detail) }

    /// Auto at one of its sizes: one history step. The open tool closes and keeps its work, so the list is in sight.
    func autoFix(_ scope: AutoScope) {
        guard disabled == nil, autoEditing == nil else { return }
        closeTool()
        let clicked = startedByPointer
        autoStep(.fix(scope)) { try await $0.editAuto(EditAutoReq(hash: $1, scope: scope)) } doc: { $0.doc } then: { [self] fix, now in
            if [.all, .fineTune].contains(scope) { autoHand = [:] } else { autoHand[scope] = nil }
            if !fix.wrote, let shown = autoShown, Set(fix.parts.map(\.id)).isSubset(of: shown.parts.map(\.id)) {
                autoList?.again = true  // what the first press did can still be taken back
                return "Nothing more to do"
            }
            autoList = AutoList(hash: hash ?? "", parts: fix.parts, steps: [(now, [])], clicked: clicked)
            return fix.parts.map(\.words).joined(separator: ", ")
        }
    }

    /// One part of the last Auto goes back to what it was before, a value set by hand too. A history step of its own.
    func autoTakeBack(_ part: AutoPart) {
        guard autoShown?.back.contains(part.id) == false else { return }
        autoStep(.back(part.id)) { try await $0.editAutoTakeBack(EditAutoTakeBackReq(hash: $1, part: part.id)) } doc: { $0 } then: { [self] _, now in
            if let at = autoList?.at, var list = autoList {
                list.steps = Array(list.steps[...at]) + [(now, list.back.union([part.id]))]
                list.at = at + 1
                list.again = false
                autoList = list
            }
            return "\(part.words): taken back"
        }
    }

    func closeAutoList() { autoList = nil }

    /// A command of the core that changes the stored edit and saves it. What was changed meanwhile (a crop, say) is saved
    /// over that, and the command then runs again on top, so neither is lost. `then` returns what is read out.
    private func autoStep<Reply: Sendable>(
        _ which: AutoEdit, _ step: @escaping (ServeClient, String) async throws -> Reply,
        doc read: @escaping (Reply) -> EditDoc, then: @escaping (Reply, JSON) -> String
    ) {
        guard let client, let hash, disabled == nil, autoEditing == nil else { return }
        autoEditing = which
        let visit = openings
        autosRunning += 1
        Task {
            defer {
                autosRunning -= 1
                if visit == openings { autoEditing = nil }  // else it is the next photo's
            }
            await flush()
            do {
                var reply: Reply?
                while true {
                    guard await allSaved(of: hash) else { return }
                    let asked = edit(of: hash)
                    try await inTurn { reply = try await step(client, hash) }
                    if visit != openings || asked == edit(of: hash) { break }
                    await settle()
                }
                guard visit == openings, let reply else { return }
                let next = try JSON(encoding: read(reply))
                adopt(next)
                syncCurve()
                let said = then(reply, doc)
                docStamp += 1
                docVersion += 1
                epoch.bump()
                uncommitted = false
                refreshFine()
                announce(said)
                invalidate()
                await loadHistory()
                succeeded()
            } catch {
                failed(error)
            }
        }
    }

    /// The document changed: the list follows an undo or redo, and ends with any other change.
    func autoDocChanged() {
        guard let list = autoList else { return }
        if let at = list.steps.lastIndex(where: { Self.sameEdit($0.doc, doc) }) {
            if list.at != at {
                autoList?.at = at
                autoList?.clicked = false
            }
        } else if wholeEdits + autosRunning > 0 {
            if list.at != nil { autoList?.at = nil }
        } else {
            autoList = nil
        }
    }

    // MARK: The badge

    /// Asks which hand-set values each Auto button would replace, once the edit is saved and quiet: the core measures the
    /// photo for it. Without an answer there is no badge.
    func handSoon() {
        handTimer?.cancel()
        guard let client, let asked = hash else { return autoHand = [:] }
        handTimer = Task {
            repeat {
                try? await Task.sleep(for: .milliseconds(400))
                if Task.isCancelled { return }
            } while opening || schedule.editing || autoEditing != nil
            for scope in [AutoScope.all, .fineTune, .light, .wb, .detail] {
                let found = uncommitted ? nil : try? await client.editAutoReplaces(EditAutoReplacesReq(hashes: [asked], scope: scope))
                guard !Task.isCancelled, asked == hash else { return }
                if autoHand[scope] != found { autoHand[scope] = found }
            }
        }
    }

    // MARK: "Which do you prefer?"

    private static let offerKey = "prefer_offer_done"

    /// Whether to offer the questions: once per library, while no photo in it has an edit.
    func readOffer() async {
        guard offer == nil, let client else { return }
        if case .bool(true)? = try? await client.localGet(LocalGetReq(key: Self.offerKey)) { return offer = false }
        let edited = GridOptions(
            descending: false, edited: true, exported: false, kept: false, minRating: 0, rejected: false, sort: .captureTime)
        guard let found = try? await client.libraryGridQuery(GridQueryReq(folder: nil, options: edited)), offer == nil else { return }
        offer = found.isEmpty
    }

    func dropOffer() {
        offer = false
        guard let client else { return }
        Task { try? await client.localSet(LocalSetReq(key: Self.offerKey, value: .bool(true))) }
    }

    /// Opens the questions on the photo's saved edit.
    func startPrefer() {
        guard disabled == nil, prefer == nil else { return }
        closeTool()
        dropOffer()
        let asked = hash
        Task {
            await flush()
            guard let hash, hash == asked, disabled == nil, prefer == nil, !uncommitted else { return }
            let questions = PreferModel(model: self, hash: hash, start: doc)
            prefer = questions
            questions.ask(0, doc)
        }
    }
}

/// The questions on one photo. Nothing is saved before the end; then the last choice is, as one ordinary edit.
@MainActor
@Observable
final class PreferModel {
    enum Side { case a, b }

    /// One question with both its pictures; the next one takes its place only when it is complete.
    struct Shown {
        let pair: PreferPair
        let a: NSImage
        let b: NSImage
    }

    /// The place of one picture, in points.
    static let picture = CGSize(width: 360, height: 270)

    unowned let model: EditModel
    let hash: String
    private let start: JSON
    private var chosen: JSON?
    var shown: Shown?
    /// The side just chosen, until the next question is there.
    private(set) var picked: Side?
    private(set) var busy = false
    private(set) var failure: String?
    private var asked: (step: Int, doc: JSON)

    init(model: EditModel, hash: String, start: JSON) {
        (self.model, self.hash, self.start, asked) = (model, hash, start, (0, start))
    }

    private var open: Bool { model.prefer === self }

    func choose(_ side: Side) {
        guard open, !busy, failure == nil, let pair = shown?.pair,
            let doc = try? JSON(encoding: (side == .a ? pair.a : pair.b).doc)
        else { return }
        (picked, chosen) = (side, doc)
        ask(pair.step + 1, doc)
    }

    func retry() { if !busy { ask(asked.step, asked.doc) } }

    func ask(_ step: Int, _ doc: JSON) {
        guard let client = model.client else { return failure = "rawflow is not running. Restart it and try again." }
        (asked, busy, failure) = ((step, doc), true, nil)
        Task {
            defer { busy = false }
            do {
                guard let pair = try await client.editPreferPair(EditPreferPairReq(docJson: doc.text(), step: step)) else {
                    if chosen == nil, open { model.app.say(.info, "There is nothing to compare on this photo.") }
                    return finish()
                }
                // One after the other: the newer of two renders would cancel the older.
                let a = try await draw(pair.a.doc, client)
                let b = try await draw(pair.b.doc, client)
                guard open else { return }
                guard let a, let b else { return failure = "The two pictures could not be drawn." }
                (shown, picked) = (Shown(pair: pair, a: a, b: b), nil)
            } catch {
                failure = AppModel.errorText(error)
            }
        }
    }

    private func draw(_ doc: EditDoc, _ client: ServeClient) async throws -> NSImage? {
        guard open, let session = model.session else { return nil }
        let text = try JSON(encoding: doc).text()
        let view = RawflowProtocol.View(
            center: [0.5, 0.5], viewport: [Int(Self.picture.width) * 2, Int(Self.picture.height) * 2], zoom: .fit)
        let result = try await client.previewHover { id in
            PreviewHoverReq(docJson: text, presetId: nil, requestId: id, session: session, view: view)
        }
        guard let copied = result.frames, let f = copied.frames.first else { return nil }
        return EditModel.image(copied, f).map { NSImage(cgImage: $0, size: .zero) }
    }

    /// After the last question, or when the person stops: what was chosen so far is kept.
    func finish() {
        guard open else { return }
        model.prefer = nil
        guard let chosen, !EditModel.sameEdit(chosen, start) else { return }
        guard model.hash == hash, model.disabled == nil, EditModel.sameEdit(model.savedDoc, start) else {
            return model.app.say(.info, "This photo was changed meanwhile, so your choices were not used.")
        }
        model.replaced(chosen)
        model.app.say(.success, "Your choices are now this photo's edit. Undo takes them back.")
    }
}
