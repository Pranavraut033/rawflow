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
private let photos = ["A1.ARW", "A2.ARW", "A3.ARW", "A4.ARW"]

@Test
func a_copy_is_checked_only_when_the_core_proves_it() {
    let states = { (done: Int, rep: BackupReport?) in PhotoCopies.states(photos, plan: plan(files, done: done), report: rep) }
    #expect(PhotoCopies.states(photos, plan: nil, report: nil) == Array(repeating: .unchecked, count: 4))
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
    #expect(PhotoCopies.states(["A1.ARW", "A1-0123abcd.ARW"], plan: two, report: report(["/c/A1.ARW"])) == [.unknown, .unknown])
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
