// SPDX-License-Identifier: GPL-3.0-or-later
// The Back up page never calls a copy checked unless the core's answers prove it.
import CoreGraphics
import RawflowProtocol
import Testing

@testable import RawflowKit

private func plan(_ files: [(String, String)], done: Int) -> BackupPlan {
    BackupPlan(
        alreadyVerified: done, bytes: 1, dest: "/b/Lisbon", edits: 0, exports: 0, exportsBytes: 0, exportsDest: nil,
        files: files.map { BackupPlanEntry(name: $0.0, size: 1, sub: $0.1) }, rejectsLeftOut: 0, selected: files.count,
        videosLeftOut: 0)
}

private func report(_ failed: [String], cancelled: Bool = false) -> BackupReport {
    BackupReport(
        alreadyVerified: 0, bytes: 1, cancelled: cancelled, dest: "/b/Lisbon", edits: 0, exports: 0,
        failed: failed.map { .object(["file": .string($0), "error": .string("no")]) }, layout: nil, method: nil, runs: nil,
        selected: 0, verified: 0)
}

private let files = [("A1.ARW", ""), ("A1.JPG", ""), ("A2.ARW", ""), ("A3.ARW", ""), ("V1.MP4", "videos")]
private func photo(_ name: String) -> Item {
    Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: .hash(name), kind: .raw, name: name,
        offline: false, path: nil, rating: 0, versions: nil)
}

private let photos = ["A1.ARW", "A2.ARW", "A3.ARW", "A4.ARW"].map(photo)

private func run(failed: Int = 0, dest: String = "/b", raws: Int = 4, id: Int = 1) -> BackupRun {
    BackupRun(
        at: "2026-12-23T18:04:05Z", bytes: 1, damaged: 0, dest: .local(value: dest), edits: 0, exports: 0, failed: failed, id: id,
        parts: BackupParts(edits: true, exports: false, raws: true), raws: raws, state: .verified, trip: "Lisbon",
        verifiedAt: "2026-12-23T18:04:05Z", videos: 0)
}

private func row(_ photo: String?, _ name: String, _ state: CopyState = .matches, bad: [BadCopy] = []) -> BackupPhoto {
    BackupPhoto(bad: bad, files: 1, name: name, photo: photo, state: state)
}

@Test
func a_copy_is_checked_only_when_the_core_proves_it() {
    let states = { (done: Int, rep: BackupReport?) in PhotoCopies.states(photos, run: nil, plan: plan(files, done: done), report: rep) }
    #expect(PhotoCopies.states(photos, run: nil, plan: nil, report: nil) == Array(repeating: .unknown, count: 4))
    #expect(states(0, nil) == [.unchecked, .unchecked, .unchecked, .leftOut])
    #expect(states(2, nil) == [.unknown, .unknown, .unknown, .leftOut])
    #expect(states(5, nil) == [.checked, .checked, .checked, .leftOut])
    // The camera JPEG failed: the photo has no whole copy. The rest is proved, also with a video that failed.
    #expect(states(4, report(["/c/A1.JPG"])) == [.failed, .checked, .checked, .leftOut])
    #expect(states(3, report(["/c/A1.JPG", "/c/V1.MP4"])) == [.failed, .checked, .checked, .leftOut])
    // Stopped, or a plan from before the backup: nothing is proved for the others.
    #expect(states(4, report(["/c/A1.JPG"], cancelled: true)) == [.failed, .unknown, .unknown, .leftOut])
    #expect(states(0, report(["/c/A1.JPG"])) == [.failed, .unknown, .unknown, .leftOut])
    // An export with a photo's name says nothing about the photo.
    #expect(states(5, report(["Exports/A1.JPG"])) == [.checked, .checked, .checked, .leftOut])

    // Two cards, one name: which photo failed is not known, so none is called checked or failed.
    let two = plan([("A1.ARW", ""), ("A1-0123abcd.ARW", "")], done: 1)
    #expect(
        PhotoCopies.states([photo("A1.ARW"), photo("A1-0123abcd.ARW")], run: nil, plan: two, report: report(["/c/A1.ARW"]))
            == [.unknown, .unknown])
}

@Test
func a_past_backup_says_how_each_copy_was() {
    let lost = [BadCopy(path: "Lisbon/A2.ARW", state: .missing), BadCopy(path: "Lisbon/exports/A2.jpg", state: .changed)]
    let checked = RunCopies(
        run: run(),
        photos: [row("A1.ARW", "A1.ARW"), row("A2.ARW", "A2.ARW", .missing, bad: lost), row("A3.ARW", "A3.ARW", .unknown)])
    let states = { (run: RunCopies, done: Int, rep: BackupReport?) in
        PhotoCopies.states(photos, run: run, plan: plan(files, done: done), report: rep)
    }
    #expect(states(checked, 4, nil) == [.checked, .missing, .damaged, .leftOut])
    #expect(PhotoCopies.states(photos, run: checked, plan: nil, report: nil) == [.checked, .missing, .damaged, .unknown])
    #expect(PhotoCopies.bad(checked[photos[1]]) == "Missing: A2.ARW. Changed: A2.jpg.")
    #expect(PhotoCopies.bad(checked[photos[0]]) == nil)

    // Files failed and nothing names them: A1 has a camera JPEG that may be missing, A2 has not. A3 did not get there, only its
    // edit did, and A4 is in no plan.
    let partly = RunCopies(
        run: run(failed: 2), photos: [row("A1.ARW", "A1.ARW"), row("A2.ARW", "A2.ARW"), row("A3.ARW", "A3-0123456789ab.json")])
    #expect(states(partly, 2, nil) == [.unknown, .checked, .unknown, .leftOut])
    // The report names them.
    #expect(states(partly, 2, report(["/c/A1.JPG", "/c/A3.ARW"])) == [.failed, .checked, .failed, .leftOut])
    // A photo the backup does not list has no checked copy; one without a RAW is known by its name.
    #expect(states(RunCopies(run: run(), photos: [row(nil, "A2.ARW")]), 1, nil) == [.unchecked, .checked, .unchecked, .leftOut])

    let runs = [run(dest: "/other", id: 3), run(id: 2), run(id: 1)]
    #expect(RunCopies.newest(runs, trip: "Lisbon", dest: .local(value: "/b"))?.id == 2)
    #expect(RunCopies.newest(runs, trip: "Rome", dest: .local(value: "/b")) == nil)
}

@Test
func the_large_picture_is_whole_inside_the_window() {
    let window = CGRect(x: 0, y: 0, width: 900, height: 700)
    for x in stride(from: CGFloat(24), through: 700, by: 169) {
        for y in stride(from: CGFloat(40), through: 600, by: 56) {
            let pair = CGRect(x: x, y: y, width: 176, height: 100)
            for aspect: CGFloat in [1.5, 0.667, 1] {
                let picture = PhotoCopies.picture(aspect: aspect, by: pair, in: window)
                #expect(window.contains(picture) && !picture.intersects(pair), "\(pair) \(picture)")
            }
        }
    }
}
