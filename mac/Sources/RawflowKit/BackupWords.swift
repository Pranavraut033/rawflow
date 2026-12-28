// SPDX-License-Identifier: GPL-3.0-or-later
// The words and symbols of the Backups view (S10 §2.7, S13 §3.10 and §3.11). Every count and state is the core's; this
// only says it.
import Foundation
import RawflowProtocol

public enum BackupWords {
    /// What a backup's state looks like: always a symbol and words, never colour alone.
    public struct Mark: Equatable, Sendable {
        public let symbol: String
        public let tone: Token
        public let text: String
        /// What to do about it, for the tooltip.
        public let hint: String
    }

    public static func mark(_ run: BackupRun, zone: TimeZone = .current) -> Mark {
        let away = run.connected == false
        // Known damage outlives a drive that is away, as it does in the core.
        if run.state == .damaged {
            return Mark(
                symbol: "xmark.octagon", tone: .danger,
                text: "\(plural(run.damaged, "file")) damaged" + (away ? " · drive not connected" : ""),
                hint: "Files are missing or changed. Back up this trip again to make good copies.")
        }
        if away {
            return Mark(
                symbol: "externaldrive.badge.xmark", tone: .warning, text: "Drive not connected",
                hint: "Connect the drive to check or restore this backup.")
        }
        switch run.state {
        case .verified:
            return Mark(
                symbol: "checkmark.circle.fill", tone: .success,
                text: run.verifiedAt.map { "Checked \(day($0, zone: zone))" } ?? "Checked",
                hint: "Every file was there and unchanged at this check.")
        case .incomplete:
            return Mark(
                symbol: "exclamationmark.triangle", tone: .warning,
                text: run.failed > 0 ? "Incomplete: \(plural(run.failed, "file")) not copied" : "Incomplete",
                hint: "Some files never got there. Back up this trip again to copy the rest.")
        case .unreachable, .damaged:
            return Mark(
                symbol: "externaldrive.badge.questionmark", tone: .warning, text: "Not reached at the last check",
                hint: "The drive or remote did not answer. Check it again when it is connected.")
        }
    }

    /// "120 RAW · 3 videos · 120 exports · edits"
    public static func parts(_ run: BackupRun) -> String {
        var parts: [String] = []
        if run.raws > 0 { parts.append("\(run.raws) RAW") }
        if run.videos > 0 { parts.append(plural(run.videos, "video")) }
        if run.exports > 0 { parts.append(plural(run.exports, "export")) }
        if run.edits > 0 { parts.append("edits") }
        return parts.joined(separator: " · ")
    }

    /// Where the backup is: one place, or two when the exports went elsewhere.
    public static func places(_ run: BackupRun, home: String = NSHomeDirectory()) -> String {
        var places: [String] = []
        for dest in [run.dest, run.exportsDest].compactMap({ $0 }) {
            let text =
                switch dest {
                case .local(let path): place(path, home: home)
                case .remote(let name): name
                }
            if !places.contains(text) { places.append(text) }
        }
        return places.joined(separator: " and ")
    }

    /// The folder is in iCloud Drive, as the core's `cloud_places` gives it.
    public static func inICloud(_ path: String) -> Bool { path.contains("/Library/Mobile Documents/com~apple~CloudDocs") }

    /// A path as people know it: "ExtSSD/backup" on a drive, "~/Pictures" at home, "iCloud Drive/rawflow".
    public static func place(_ path: String, home: String = NSHomeDirectory()) -> String {
        if inICloud(path), let end = path.range(of: "com~apple~CloudDocs")?.upperBound {
            return "iCloud Drive" + path[end...]
        }
        if path.hasPrefix("/Volumes/") { return String(path.dropFirst("/Volumes/".count)) }
        if path == home || path.hasPrefix(home + "/") { return "~" + path.dropFirst(home.count) }
        return path
    }

    /// The core's time, UTC without a zone ("2026-12-23T18:04:05", or with a space from SQLite), as "23 Dec 2026"; as it is
    /// when it cannot be read.
    public static func day(_ iso: String, time: Bool = false, zone: TimeZone = .current) -> String {
        guard let date = date(iso) else { return iso }
        var style = english(zone).day(.twoDigits).month(.abbreviated).year()
        if time { style = style.hour().minute() }
        return date.formatted(style)
    }

    /// The core's time in a list, as short as it can be: "14:32" today, else "23 Dec", with the year when it is another.
    public static func short(_ iso: String, now: Date = .now, zone: TimeZone = .current) -> String {
        guard let date = date(iso) else { return iso }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = zone
        let style = english(zone)
        if calendar.isDate(date, inSameDayAs: now) { return date.formatted(style.hour().minute()) }
        let day = style.day().month(.abbreviated)
        return date.formatted(calendar.isDate(date, equalTo: now, toGranularity: .year) ? day : day.year())
    }

    private static func date(_ iso: String) -> Date? {
        try? Date(iso.prefix(19).replacingOccurrences(of: " ", with: "T") + "Z", strategy: .iso8601)
    }

    /// The app's words are English, so its dates are too.
    private static func english(_ zone: TimeZone) -> Date.FormatStyle {
        Date.FormatStyle(locale: Locale(identifier: "en_GB"), timeZone: zone)
    }

    /// What a restore will do: what is copied where, then what is left alone.
    public static func sentence(_ plan: RestorePlan, home: String = NSHomeDirectory()) -> String {
        var parts: [String] = []
        if plan.raws > 0 { parts.append(plural(plan.raws, "RAW file")) }
        if plan.edits > 0 {
            parts.append(plan.raws == 0 ? plural(plan.edits, "edit") : plan.raws == 1 ? "its edit" : "their edits")
        }
        if plan.videos > 0 { parts.append(plural(plan.videos, "video")) }
        if plan.exports > 0 { parts.append(plural(plan.exports, "export")) }
        let list = parts.count > 1 ? parts.dropLast().joined(separator: ", ") + " and " + parts.last! : parts.joined()
        var text = "Copies \(list) to \(place(plan.target, home: home))."
        if plan.alreadyThere > 0 {
            text += " \(plural(plan.alreadyThere, "file")) already there \(plan.alreadyThere == 1 ? "is" : "are") skipped."
        }
        if plan.editsKept > 0 {
            text += " \(plural(plan.editsKept, "photo")) already in the library \(keeps(plan.editsKept))."
        }
        return text
    }

    /// What a restore did, short enough for a toast.
    public static func restored(_ report: RestoreReport) -> String {
        if report.cancelled { return "Restore of \(report.trip) stopped after \(plural(report.copied, "file"))." }
        return "\(report.trip): \(plural(report.copied, "file")) restored"
            + (report.alreadyThere > 0 ? ", \(report.alreadyThere) already there" : "")
            + (report.failed.isEmpty ? "." : ", \(report.failed.count) could not be restored.")
    }

    /// What became of the edits that were not put back; nil when there is nothing to say.
    public static func editsNote(_ report: RestoreReport) -> String? {
        var parts: [String] = []
        if report.editsKept > 0 { parts.append("\(plural(report.editsKept, "photo")) \(keeps(report.editsKept)).") }
        if report.editsNoPhoto > 0 {
            parts.append(
                "\(plural(report.editsNoPhoto, "edit")) \(report.editsNoPhoto == 1 ? "was" : "were") not used, because the photo is not in this backup.")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " ")
    }

    /// What a check found; `fine` when every copy is there and unchanged.
    public static func checked(_ runs: [BackupRun]) -> (text: String, fine: Bool) {
        let words: [(RunState, String)] = [
            (.damaged, "damaged"), (.incomplete, "incomplete"), (.unreachable, "not reached"),
        ]
        let bad = words.compactMap { state, word -> String? in
            let n = runs.filter { $0.state == state }.count
            return n > 0 ? "\(n) \(word)" : nil
        }
        if bad.isEmpty { return ("\(plural(runs.count, "backup")) checked: every file is there and unchanged.", true) }
        return ("\(plural(runs.count, "backup")) checked: \(bad.joined(separator: ", ")).", false)
    }

    private static func keeps(_ n: Int) -> String { n == 1 ? "keeps its current edits" : "keep their current edits" }

    private static func plural(_ n: Int, _ one: String) -> String { "\(n) \(one)\(n == 1 ? "" : "s")" }
}
