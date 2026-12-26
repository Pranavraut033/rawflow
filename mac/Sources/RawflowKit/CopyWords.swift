// SPDX-License-Identifier: GPL-3.0-or-later
// The words of Settings › Library copies (S04 items 35-38). Every count is the core's; this only says it.
import Foundation
import RawflowProtocol

public enum CopyWords {
    /// "03 Dec 2026", or "03 Dec 2026 at 14:05, before a restore".
    public static func title(_ copy: LibraryCopy) -> String {
        switch copy.kind {
        case .daily: day(copy)
        case .beforeRestore: "\(moment(copy)), before a restore"
        }
    }

    /// "120 photos, 35 edited · 1.2 MB"
    public static func holds(_ copy: LibraryCopy) -> String {
        [count(copy.photos, copy.edits), copy.bytes.formatted(.byteCount(style: .file).locale(english))]
            .compactMap { $0 }.joined(separator: " · ")
    }

    public static func last(_ copies: [LibraryCopy]) -> String {
        copies.first.map { "Last copy: \(title($0))" } ?? "No copies yet. The first is made once your library has photos."
    }

    public static func question(_ copy: LibraryCopy) -> String { "Go back to the library of \(moment(copy))?" }

    /// What a restore does, before it is done.
    public static func sentence(_ plan: CopyPlan) -> String {
        let then = count(plan.copy.photos, plan.copy.edits).map { " (\($0))" } ?? ""
        let now = count(plan.photosNow, plan.editsNow).map { " (\($0))" } ?? ""
        return "Your edits, ratings, flags and folders go back to how they were then\(then). What you changed since is no "
            + "longer in the library.\n\nYour library as it is now\(now) is kept as a copy first, so you can come back to it. "
            + "Your photo files are not touched."
    }

    /// `damaged`: where the library before went when it was too damaged to be copied.
    public static func restored(_ copy: LibraryCopy, damaged: String? = nil) -> String {
        "Your library is back to \(moment(copy))." + (damaged.map { " The damaged one is kept as \($0)." } ?? "")
    }

    private static let english = Locale(identifier: "en_GB")

    private static func count(_ photos: Int?, _ edits: Int?) -> String? {
        photos.map { "\($0) photo\($0 == 1 ? "" : "s"), \(edits ?? 0) edited" }
    }

    /// The core's dates are local already, so they are read and written in one zone.
    private static func day(_ copy: LibraryCopy) -> String { BackupWords.day("\(copy.date.prefix(10))T00:00:00", zone: .gmt) }
    private static func moment(_ copy: LibraryCopy) -> String {
        copy.date.count > 10 ? "\(day(copy)) at \(copy.date.dropFirst(11).prefix(5))" : day(copy)
    }
}
