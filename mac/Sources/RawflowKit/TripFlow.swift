// SPDX-License-Identifier: GPL-3.0-or-later
// How a trip's status reads on screen (S13 §3.8): the marks of the step bar and the words on its buttons. The next step
// is the core's `next` and `also`, the counts are its counts; this only says them.
import RawflowProtocol

/// A step of the bar, from the card to the freed card.
public enum FlowStep: CaseIterable, Sendable {
    case importing, cull, edit, export, backUp, freeCard

    public var label: String {
        switch self {
        case .importing: "Import"
        case .cull: "Cull"
        case .edit: "Edit"
        case .export: "Export"
        case .backUp: "Back up"
        case .freeCard: "Free card"
        }
    }

    /// Shown only to those who asked for backing up and clearing the card.
    public var backsUp: Bool { self == .backUp || self == .freeCard }

    public var symbol: String {
        switch self {
        case .importing: "square.and.arrow.down"
        case .cull: "flag"
        case .edit: "slider.horizontal.3"
        case .export: "square.and.arrow.up"
        case .backUp: "externaldrive"
        case .freeCard: "sdcard"
        }
    }
}

/// How one step is drawn.
public struct FlowMark: Equatable, Sendable {
    public enum State: Equatable, Sendable { case done, current, later }

    public struct Count: Equatable, Sendable {
        public let done: Int
        public let total: Int
    }

    public let step: FlowStep
    public let state: State
    public let count: Count?

    /// "Edit, now, 41 of 120"
    public var spoken: String {
        let state = switch self.state {
        case .done: "done"
        case .current: "now"
        case .later: "not done"
        }
        return ([step.label, state] + (count.map { ["\($0.done) of \($0.total)"] } ?? [])).joined(separator: ", ")
    }
}

/// A button that leads on.
public struct FlowButton: Equatable, Sendable {
    public enum Target: Equatable, Sendable {
        case step(FlowStep)
        /// The folder the exported files are in.
        case exportsFolder
    }

    public let label: String
    public let target: Target
}

/// One fact of a trip in the folder list: always a symbol and words.
public struct TripChip: Equatable, Sendable {
    public let symbol: String
    public let label: String
    /// The symbol's colour.
    public let tone: Token
}

extension TripStatus {
    /// Where the trip stands while backing up and clearing the card are hidden: the step after those two. The counts stay.
    public var withoutBackingUp: TripStatus {
        let (step, other): (TripStep, TripAlso?) =
            switch next {
            // The core comes to Free card before the export too, for a trip nobody worked on yet.
            case .freeCard where notExported > 0: culled || card == nil ? (.edit, nil) : (.cull, .edit)
            case .backUp, .freeCard: (.done, exportsDirs.isEmpty ? nil : .openExports)
            default: (next, also == .backUp ? nil : also)
            }
        return TripStatus(
            also: other, backup: backup, card: card, changed: changed, culled: culled, edited: edited, exported: exported,
            exportsDirs: exportsDirs, folder: folder, name: name, neverExported: neverExported, next: step, photos: photos,
            rejects: rejects, trip: trip)
    }

    /// At most two: the core's `next`, then one more fact that is not what `next` says already. `backingUp` is false while
    /// that is hidden.
    public func chips(backingUp: Bool = true) -> [TripChip] {
        let export = TripChip(symbol: FlowStep.export.symbol, label: "\(notExported) to export", tone: .accent)
        let first =
            switch next {
            case .cull: TripChip(symbol: FlowStep.cull.symbol, label: "To cull", tone: .accent)
            case .edit: TripChip(symbol: FlowStep.edit.symbol, label: "To edit", tone: .accent)
            case .export: export
            case .backUp: TripChip(symbol: FlowStep.backUp.symbol, label: "To back up", tone: .accent)
            case .freeCard: TripChip(symbol: FlowStep.freeCard.symbol, label: "Card can be freed", tone: .accent)
            case .done: TripChip(symbol: "checkmark.circle.fill", label: "Done", tone: .success)
            }
        if next == .done { return [first] }
        // The card can go before every photo is exported.
        if next == .freeCard, notExported > 0 { return [first, export] }
        let saved = backingUp && marks.contains { $0.step == .backUp && $0.state == .done }
        return saved ? [first, TripChip(symbol: "externaldrive.badge.checkmark", label: "Backed up", tone: .success)] : [first]
    }

    /// Photos that are not rejects, and those of them not exported as they are now.
    public var kept: Int { exported + changed + neverExported }
    public var notExported: Int { changed + neverExported }

    /// The bar's steps. Photos added with "Add folder" came from no card, so they have no Import, Cull or Free card.
    public var marks: [FlowMark] {
        let current: FlowStep? =
            switch next {
            case .cull: .cull
            case .edit: .edit
            case .export: .export
            case .backUp: .backUp
            case .freeCard: .freeCard
            case .done: nil
            }
        let steps: [FlowStep] = card == nil ? [.edit, .export, .backUp] : FlowStep.allCases
        // An auto look counts as an edit, so before Export every photo may count as edited: no tick and no count then.
        let editing = next != .cull && next != .edit
        let (raws, edits, exports) = (backup.raws, backup.edits, backup.exports)
        let files = raws.files + edits.files + exports.files
        let saved = raws.saved + edits.saved + exports.saved
        // Done, the core may have left exports out on purpose (a backup without them was the person's choice).
        let backedUp =
            (next == .done || files > 0) && raws.saved == raws.files && edits.saved == edits.files
            && (next == .done || exports.saved == exports.files)
        return steps.map { step in
            let (done, count): (Bool, FlowMark.Count?) =
                switch step {
                case .importing: (true, nil)
                case .cull: (culled, nil)
                case .edit:
                    (editing && edited == kept, editing ? FlowMark.Count(done: edited, total: kept) : nil)
                case .export: (kept > 0 && notExported == 0, FlowMark.Count(done: exported, total: kept))
                case .backUp: (backedUp, FlowMark.Count(done: saved, total: files))
                case .freeCard: (card?.freed == true, nil)
                }
            let state: FlowMark.State = step == current ? .current : done ? .done : .later
            // A step not begun says nothing.
            let shown = count.flatMap { state == .done || $0.total == 0 || state == .later && $0.done == 0 ? nil : $0 }
            return FlowMark(step: step, state: state, count: shown)
        }
    }

    /// The one main button: the core's `next`; nil when the trip is complete. Straight after an export that left photos
    /// out, `next` is still Export, and going on means Edit.
    public func nextButton(afterExport: Bool = false) -> FlowButton? {
        switch next {
        case .cull: FlowButton(label: "Cull photos", target: .step(.cull))
        case .edit: FlowButton(label: "Edit photos", target: .step(.edit))
        case .export where afterExport: FlowButton(label: "Continue editing", target: .step(.edit))
        case .export: FlowButton(label: "Export photos", target: .step(.export))
        case .backUp: FlowButton(label: backUpLabel, target: .step(.backUp))
        case .freeCard: FlowButton(label: "Free card", target: .step(.freeCard))
        case .done: nil
        }
    }

    /// The quieter choice beside it: the core's `also`.
    public var alsoButton: FlowButton? {
        switch also {
        case .edit: FlowButton(label: "Edit photos", target: .step(.edit))
        case .backUp: FlowButton(label: "Back up now", target: .step(.backUp))
        case .openExports: FlowButton(label: "Open exports folder", target: .exportsFolder)
        case nil: nil
        }
    }

    private var backUpLabel: String {
        let raws = backup.raws.saved < backup.raws.files
        let exports = backup.exports.saved < backup.exports.files
        return switch (raws, exports) {
        case (true, true): "Back up RAWs and exports"
        case (true, false): "Back up RAWs"
        case (false, true): "Back up exports"
        case (false, false): "Back up"
        }
    }
}

extension [Folder] {
    /// The one library folder all `paths` are in, the innermost where folders nest; nil when they are in several or none.
    public func holding(_ paths: [String]) -> Int? {
        let ids = Set(paths.map { path in
            filter { path.hasPrefix($0.path.hasSuffix("/") ? $0.path : $0.path + "/") }.max { $0.path.count < $1.path.count }?.id
        })
        return ids.count == 1 ? ids.first ?? nil : nil
    }
}
