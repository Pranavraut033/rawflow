// SPDX-License-Identifier: GPL-3.0-or-later
// The Back up page's pairs (S15 §5.2): what is known of each photo's copy, and where the large picture floats. The core
// says how the copies of a past backup were when they were last read; for a photo it has no word on, its plan and report
// count and name files, and that photo is called checked only when they leave no room for doubt.
import CoreGraphics
import Foundation
import RawflowProtocol

public enum PairState: Equatable, Sendable {
    /// Every file of the photo has a checked copy at this place.
    case checked
    case unchecked
    /// Nothing was read yet, or some copies at this place are checked and the core does not say whether this one is.
    case unknown
    /// It failed before and is being copied again.
    case copying
    /// The choices leave it out: a reject, or a photo that did not come from the card.
    case leftOut
    /// The last backup made no good copy.
    case failed
    /// What the last check found of a copy that was there before.
    case missing, changed
    /// That check found damage in the backup and did not say where.
    case damaged

    /// The copy is of no use: it curls up, and holding it copies again.
    public var bad: Bool { [.failed, .missing, .changed].contains(self) }
}

/// A past backup at the place chosen now, and what the core says of its photos.
public struct RunCopies: Equatable, Sendable {
    public let run: BackupRun
    private let rows: [ItemKey: BackupPhoto]
    /// Files the core ties to no RAW: videos and photos that are only a JPEG. nil for a name that is there twice.
    private let loose: [String: BackupPhoto?]

    public init(run: BackupRun, photos: [BackupPhoto]) {
        self.run = run
        rows = Dictionary(photos.compactMap { row in row.photo.map { (.hash($0), row) } }, uniquingKeysWith: { first, _ in first })
        loose = Dictionary(photos.filter { $0.photo == nil }.map { ($0.name.lowercased(), $0) }, uniquingKeysWith: { _, _ in nil })
    }

    public subscript(_ item: Item) -> BackupPhoto? { rows[item.key] ?? loose[item.name.lowercased()] ?? nil }

    /// The newest backup of the trip's RAW files at `dest`: it lists every good copy there, also those made earlier.
    public static func newest(_ runs: [BackupRun], trip: String, dest: CardDest) -> BackupRun? {
        runs.first { $0.trip == trip && $0.folder == nil && $0.dest == dest && $0.parts.raws }
    }
}

public enum PhotoCopies {
    /// The states of `photos`, in their order. `again` names the ones being copied again.
    public static func states(
        _ photos: [Item], run: RunCopies?, plan: BackupPlan?, report: BackupReport?, again: Set<String> = []
    ) -> [PairState] {
        let names = photos.map(\.name)
        guard let plan else {
            return photos.map { again.contains($0.name) ? .copying : said(run?[$0], of: $0, whole: run?.run.failed == 0) ?? .unknown }
        }
        let shown = Dictionary(names.map { (stem($0), 1) }, uniquingKeysWith: +)
        let videos = Set(plan.files.filter { $0.sub == "videos" }.map(\.name))
        let raws = plan.files.filter { $0.sub != "videos" }.map(\.name)
        let files = Set(raws)
        let planned = Dictionary(raws.map { (stem($0), 1) }, uniquingKeysWith: +)
        var (failed, placed, lost): (Set<String>, Int, Bool) = ([], 0, false)
        for row in report?.failed ?? [] {
            // A path on the card is whole; edits and exports are named from the backup's folder, and are no photo's copy.
            guard case .object(let row) = row, case .string(let path)? = row["file"], path.hasPrefix("/") else { continue }
            let name = String(path.split(separator: "/").last ?? "")
            let photo = stem(name)
            // Two files with one name on two cards: the core keeps the second as "<name>-<8 characters>" but reports the
            // card's name, so which of them it means is not known.
            let twice = planned.keys.contains { $0.count == photo.count + 9 && $0.hasPrefix(photo + "-") }
            if videos.contains(name) {
                placed += 1
            } else if files.contains(name), shown[photo] == 1, !twice {
                failed.insert(photo)
                placed += 1
            } else if files.contains(name) || twice {
                lost = true
            }
        }
        let open = plan.selected - plan.alreadyVerified
        let sure = !lost && (open == 0 || report?.cancelled == false && open <= placed)
        // The core lists the copies that got there. Of a backup with failures only the report can name what is missing.
        let named = run?.run.failed == 0 || report?.cancelled == false && !lost
        return photos.map { item in
            let photo = stem(item.name)
            if again.contains(item.name) { return .copying }
            if failed.contains(photo) { return .failed }
            if let state = said(run?[item], of: item, whole: named || planned[photo] == 1) { return state }
            if planned[photo] == nil { return .leftOut }
            if sure { return .checked }
            // The backup lists every good copy there, so a photo it does not list has none that was checked.
            if let run, run[item] == nil, plan.alreadyVerified <= run.run.raws + run.run.videos { return .unchecked }
            return plan.alreadyVerified == 0 && report == nil ? .unchecked : .unknown
        }
    }

    /// What the core's row says; nil when it leaves open whether every file of the photo has a good copy. `whole`: no other
    /// file of it can be missing from the row.
    private static func said(_ row: BackupPhoto?, of item: Item, whole: Bool) -> PairState? {
        switch row?.state {
        case .missing: .missing
        case .changed: .changed
        case .unknown: .damaged
        // A row that begins with another kind of file holds the photo's edit or export, not the photo.
        case .matches where whole && kind(row?.name ?? "") == kind(item.name): .checked
        default: nil
        }
    }

    /// "Missing: A1.ARW. Changed: A1.JPG."; nil when no copy is known to be bad.
    public static func bad(_ row: BackupPhoto?) -> String? {
        let words = [(CopyState.missing, "Missing"), (.changed, "Changed")].compactMap { state, word in
            let names = (row?.bad ?? []).filter { $0.state == state }.map { ($0.path as NSString).lastPathComponent }
            return names.isEmpty ? nil : "\(word): \(names.joined(separator: ", "))."
        }
        return words.isEmpty ? nil : words.joined(separator: " ")
    }

    /// A failed row as "name: why"; nil when it is not one.
    public static func reason(_ row: JSON) -> String? {
        guard case .object(let row) = row, case .string(let file)? = row["file"], case .string(let why)? = row["error"] else {
            return nil
        }
        return "\(file.split(separator: "/").last ?? ""): \(why)"
    }

    /// A RAW file and its camera JPEG are one photo.
    private static func stem(_ name: String) -> String { (name as NSString).deletingPathExtension.lowercased() }

    private static func kind(_ name: String) -> String { (name as NSString).pathExtension.lowercased() }

    /// Where the large picture floats: above the pair, or below when there is more room there; as large as fits, and whole
    /// inside `window`.
    public static func picture(aspect: CGFloat, by pair: CGRect, in window: CGRect) -> CGRect {
        let (margin, gap): (CGFloat, CGFloat) = (16, 12)
        let room = window.insetBy(dx: margin, dy: margin)
        let (above, below) = (pair.minY - gap - room.minY, room.maxY - pair.maxY - gap)
        let most: CGFloat = 340
        let up = above >= min(most, below)
        // In a very low window it covers the pair rather than shrink to nothing.
        let high = min(most, room.height, max(160, up ? above : below))
        let width = min(480, room.width, high * aspect)
        let size = CGSize(width: width, height: width / aspect)
        let y = up ? pair.minY - gap - size.height : pair.maxY + gap
        return CGRect(
            origin: CGPoint(
                x: min(room.maxX - size.width, max(room.minX, pair.midX - size.width / 2)),
                y: min(room.maxY - size.height, max(room.minY, y))),
            size: size)
    }
}
