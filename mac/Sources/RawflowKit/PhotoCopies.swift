// SPDX-License-Identifier: GPL-3.0-or-later
// The Back up page's pairs (S15 §5.2): what is known of each photo's copy, from the core's plan and report, and where the
// large picture floats. The core names the files that failed and counts the ones it has checked, so a photo is called
// checked only when that count leaves no room for doubt.
import CoreGraphics
import Foundation
import RawflowProtocol

public enum CopyState: Equatable, Sendable {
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
}

public enum PhotoCopies {
    /// The states of the photos named `names`, in their order. `again` are the ones being copied again.
    public static func states(
        _ names: [String], plan: BackupPlan?, report: BackupReport?, again: Set<String> = []
    ) -> [CopyState] {
        guard let plan else { return names.map { _ in .unknown } }
        let shown = Dictionary(names.map { (stem($0), 1) }, uniquingKeysWith: +)
        let videos = Set(plan.files.filter { $0.sub == "videos" }.map(\.name))
        let files = Set(plan.files.filter { $0.sub != "videos" }.map(\.name))
        let planned = Set(files.map(stem))
        var (failed, placed, lost): (Set<String>, Int, Bool) = ([], 0, false)
        for row in report?.failed ?? [] {
            // A path on the card is whole; edits and exports are named from the backup's folder, and are no photo's copy.
            guard case .object(let row) = row, case .string(let path)? = row["file"], path.hasPrefix("/") else { continue }
            let name = String(path.split(separator: "/").last ?? "")
            let photo = stem(name)
            // Two files with one name on two cards: the core keeps the second as "<name>-<8 characters>" but reports the
            // card's name, so which of them it means is not known.
            let twice = planned.contains { $0.count == photo.count + 9 && $0.hasPrefix(photo + "-") }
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
        return names.map { name in
            let photo = stem(name)
            if again.contains(name) { return .copying }
            if failed.contains(photo) { return .failed }
            if !planned.contains(photo) { return .leftOut }
            return sure ? .checked : plan.alreadyVerified == 0 && report == nil ? .unchecked : .unknown
        }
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
