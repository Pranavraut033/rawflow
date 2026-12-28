// SPDX-License-Identifier: GPL-3.0-or-later
// What the Import page may say of a photo (S15 E9): never checked before the report, and never one that was not copied.
import RawflowProtocol
import Testing

@testable import RawflowKit

private func step(_ done: Int, of total: Int, _ path: String) -> JobProgress {
    JobProgress(current: path, done: done, job: 1, kind: .cardImportTrips, total: total)
}

private func report(_ trips: [(name: String, found: Int, conflicts: [String])], cancelled: Bool = false) -> TripsReport {
    TripsReport(
        cancelled: cancelled, leftOut: [:],
        trips: trips.map { t in
            TripImport(
                complete: !cancelled, dir: "/trips/\(t.name)", name: t.name,
                report: ImportReport(
                    alreadyImported: 0, bytesCopied: 0, cacheDir: "", cancelled: cancelled, conflicts: t.conflicts,
                    imported: t.found - t.conflicts.count, jpegPairs: 0, leftOut: [:], photosFound: t.found, shoot: t.name,
                    videoBytes: 0, videos: 0))
        })
}

private func reel() -> ImportReel {
    ImportReel(
        card: "/Volumes/C",
        planned: [.init(title: "Lisbon", when: "2026-12-09", photos: 3), .init(title: "Porto", when: "2026-12-12", photos: 2)])
}

@Test
func s15_e9_nothing_is_checked_before_the_report_and_a_conflict_never_is() {
    var r = reel()
    r.progress(step(1, of: 5, "/Volumes/C/A.NEF"))
    r.progress(step(3, of: 5, "/Volumes/C/C.NEF"))  // the event for the second was left out
    #expect(r.frames.map(\.state) == [.copied, .copied, .copied, .waiting, .waiting])
    #expect(r.count(r.days[0].frames) == "3 of 3 read")
    r.progress(step(5, of: 5, "/Volumes/C/E.NEF"))
    r.finish(report([("Lisbon", 3, ["/Volumes/C/C.NEF"]), ("Porto", 2, [])]))
    #expect(r.frames[2].state == .failed("Not copied: another photo has this name"))
    #expect(r.frames.enumerated().allSatisfy { $0.offset == 2 || $0.element.state == .checked })

    // A conflict that no event named may be any unnamed photo, so none of those is called checked.
    var unsure = reel()
    unsure.progress(step(1, of: 5, "/Volumes/C/A.NEF"))
    unsure.progress(step(5, of: 5, "/Volumes/C/E.NEF"))
    unsure.finish(report([("Lisbon", 3, ["/Volumes/C/B.NEF"]), ("Porto", 2, [])]))
    #expect(unsure.frames.map(\.state) == [.checked, .copied, .copied, .copied, .checked])
}

@Test
func the_jobs_later_counts_are_not_photos_and_a_stop_keeps_what_was_copied() {
    var r = reel()
    r.progress(step(2, of: 5, "/Volumes/C/B.NEF"))
    r.progress(step(4, of: 5, "/trips/Lisbon/D.NEF"))  // the folder being read
    #expect(r.read == 2)
    r.finish(report([("Lisbon", 2, []), ("Porto", 0, [])], cancelled: true))
    #expect(r.frames.map(\.state) == [.checked, .checked, .waiting, .waiting, .waiting])
}

@Test
func the_engines_total_wins_and_pieces_do_not_mix_days() {
    #expect(reel().pieces(of: 2).map(\.frames) == [0..<2, 2..<3, 3..<5])
    var r = reel()
    r.progress(step(1, of: 4, "/Volumes/C/A.NEF"))
    #expect(r.days.map(\.frames) == [0..<4])
    r.progress(step(4, of: 4, "/Volumes/C/D.NEF"))
    r.finish(report([("Lisbon", 3, []), ("Porto", 1, [])]))
    #expect(r.days.map(\.frames) == [0..<3, 3..<4])
}
