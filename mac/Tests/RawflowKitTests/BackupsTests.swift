// SPDX-License-Identifier: GPL-3.0-or-later
// The Backups view: its words, and its model on a FakeTransport (restore goes only by the plan's id).
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private let utc = TimeZone(identifier: "UTC")!

private func run(
    _ state: RunState = .verified, connected: Bool? = true, raws: Int = 120, videos: Int = 0, edits: Int = 0,
    exports: Int = 0, failed: Int = 0, damaged: Int = 0, dest: CardDest? = .local(value: "/Volumes/ExtSSD/backup"),
    exportsDest: CardDest? = nil, verifiedAt: String? = "2026-12-23T18:04:05"
) -> BackupRun {
    BackupRun(
        at: "2026-11-02T08:00:00", bytes: 1, connected: connected, damaged: damaged, dest: dest, edits: edits,
        exports: exports, exportsDest: exportsDest, failed: failed, folder: nil, id: 1,
        parts: BackupParts(edits: true, exports: true, raws: true), raws: raws, state: state, trip: "Lisbon",
        verifiedAt: verifiedAt, videos: videos)
}

private func plan(raws: Int, videos: Int = 0, edits: Int = 0, exports: Int = 0, there: Int = 0, kept: Int = 0) -> RestorePlan {
    RestorePlan(
        alreadyThere: there, bytes: 1, dir: "/Users/me/Pictures/Lisbon", edits: edits, editsKept: kept, exports: exports,
        exportsDir: "/Users/me/Pictures/Exports/Lisbon", id: "a1", raws: raws, run: 1, target: "/Users/me/Pictures",
        trip: "Lisbon", videos: videos)
}

@Test
func backup_marks() {
    let text = { (r: BackupRun) in BackupWords.mark(r, zone: utc).text }
    #expect(text(run()) == "Checked 23 Dec 2026")
    #expect(text(run(verifiedAt: nil)) == "Checked")
    #expect(text(run(connected: nil)) == "Checked 23 Dec 2026")  // a remote: not known before a check
    #expect(text(run(connected: false)) == "Drive not connected")
    #expect(text(run(.incomplete, failed: 1)) == "Incomplete: 1 file not copied")
    #expect(text(run(.unreachable)) == "Not reached at the last check")
    #expect(text(run(.damaged, damaged: 3)) == "3 files damaged")
    #expect(text(run(.damaged, connected: false, damaged: 3)) == "3 files damaged · drive not connected")
    let tones = [RunState.verified, .incomplete, .unreachable, .damaged].map { BackupWords.mark(run($0), zone: utc).tone }
    #expect(tones == [.success, .warning, .warning, .danger])
}

@Test
func backup_parts_places_and_days() {
    #expect(BackupWords.parts(run(videos: 1, edits: 9, exports: 120)) == "120 RAW · 1 video · 120 exports · edits")
    #expect(BackupWords.parts(run(raws: 0, exports: 2)) == "2 exports")
    #expect(BackupWords.places(run()) == "ExtSSD/backup")
    #expect(
        BackupWords.places(run(exportsDest: .remote(value: "pCloud:photos"))) == "ExtSSD/backup and pCloud:photos")
    #expect(BackupWords.places(run(exportsDest: .local(value: "/Volumes/ExtSSD/backup"))) == "ExtSSD/backup")
    #expect(BackupWords.place("/Users/me/Pictures", home: "/Users/me") == "~/Pictures")
    #expect(BackupWords.place("/Users/mellow", home: "/Users/me") == "/Users/mellow")
    #expect(BackupWords.day("2026-11-02T08:00:00", zone: utc) == "02 Nov 2026")
    #expect(BackupWords.day("2026-11-02 08:00:00", time: true, zone: utc).hasPrefix("02 Nov 2026"))
    #expect(BackupWords.day("2026-11-02T23:30:00", zone: TimeZone(secondsFromGMT: 3600)!) == "03 Nov 2026")
    #expect(BackupWords.day("yesterday") == "yesterday")
}

@Test
func backup_restore_sentence() {
    #expect(
        BackupWords.sentence(plan(raws: 120, edits: 40, exports: 120, there: 5, kept: 3), home: "/Users/me")
            == "Copies 120 RAW files, their edits and 120 exports to ~/Pictures. 5 files already there are skipped."
            + " 3 photos already in the library keep their current edits.")
    #expect(
        BackupWords.sentence(plan(raws: 1, edits: 1, there: 1, kept: 1), home: "/Users/me")
            == "Copies 1 RAW file and its edit to ~/Pictures. 1 file already there is skipped."
            + " 1 photo already in the library keeps its current edits.")
    #expect(BackupWords.sentence(plan(raws: 0, exports: 1), home: "/Users/me") == "Copies 1 export to ~/Pictures.")
}

@Test
func backup_check_result() {
    #expect(BackupWords.checked([run(), run()]).fine)
    let bad = BackupWords.checked([run(), run(.damaged), run(.unreachable)])
    #expect(!bad.fine && bad.text == "3 backups checked: 1 damaged, 1 not reached.")
}

@Test
func backup_restore_result() {
    let report = { (cancelled: Bool, failed: Int, kept: Int, unused: Int) in
        RestoreReport(
            alreadyThere: 2, bytes: 1, cancelled: cancelled, copied: 9, dir: "/p", editsApplied: 0, editsKept: kept,
            editsNoPhoto: unused, exportsDir: "/e", failed: Array(repeating: RestoreFailure(error: "e", file: "f"), count: failed),
            folder: nil, plan: "a1", trip: "Lisbon")
    }
    #expect(BackupWords.restored(report(false, 0, 0, 0)) == "Lisbon: 9 files restored, 2 already there.")
    #expect(BackupWords.restored(report(false, 1, 0, 0)) == "Lisbon: 9 files restored, 2 already there, 1 could not be restored.")
    #expect(BackupWords.restored(report(true, 0, 0, 0)) == "Restore of Lisbon stopped after 9 files.")
    #expect(BackupWords.editsNote(report(false, 0, 0, 0)) == nil)
    #expect(
        BackupWords.editsNote(report(false, 0, 1, 2))
            == "1 photo keeps its current edits. 2 edits were not used, because the photo is not in this backup.")
}

private let runJSON =
    #"{"at":"2026-11-02T08:00:00","bytes":1,"connected":true,"damaged":0,"dest":{"kind":"local","value":"/Volumes/X"},"edits":0,"exports":0,"exports_dest":null,"failed":0,"folder":null,"id":7,"parts":{"edits":false,"exports":false,"raws":true},"raws":2,"state":"STATE","trip":"Lisbon","verified_at":null,"videos":0}"#

@MainActor
@Test
func a_check_reads_the_whole_list_again() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.backups
    #expect(model === app.backups)

    let row = runJSON.replacingOccurrences(of: "STATE", with: "damaged")
    async let checked: Void = model.check()
    let req = try await answer(pipe, client, .backupCheck, "4")
    #expect(req == .object(["runs": .array([])]))
    await client.receive(
        Serve.event("job_done", #"{"kind":"\#(JobKind.backupCheck.rawValue)","job":4,"result":{"kind":"\#(JobKind.backupCheck.rawValue)","value":[\#(row)]}}"#))
    try await answer(pipe, client, .backupRuns, "[\(row)]")
    await checked
    #expect(model.runs?.map(\.state) == [.damaged])
    #expect(!model.checkRun.running)
    #expect(app.toasts.map(\.kind) == [.warning])
}

@MainActor
@Test
func a_restore_applies_the_plan_by_id_and_keeps_its_failures() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.backups

    async let done: Void = model.apply("a1", trip: "Lisbon")
    let req = try await answer(pipe, client, .backupRestoreApply, "5")
    #expect(req == .object(["plan_id": .string("a1")]))
    await client.receive(
        Serve.event(
            "job_done",
            #"{"kind":"backup_restore","job":5,"result":{"kind":"backup_restore","value":{"already_there":0,"bytes":1,"cancelled":false,"copied":1,"dir":"/p/Lisbon","edits_applied":0,"edits_kept":0,"edits_no_photo":0,"exports_dir":"/p/Exports/Lisbon","failed":[{"error":"damaged","file":"b.nef"}],"folder":3,"plan":"a1","trip":"Lisbon"}}}"#
        ))
    await done
    #expect(model.restoreRun.value?.failed.map(\.file) == ["b.nef"])
    #expect(app.toasts.map(\.kind) == [.warning])
    #expect(app.toasts.first?.action?.label == "Show in Library")
}

@Test
func icloud_is_named_as_people_know_it() {
    let path = "/Users/me/Library/Mobile Documents/com~apple~CloudDocs/rawflow"
    #expect(BackupWords.place(path, home: "/Users/me") == "iCloud Drive/rawflow")
    #expect(!BackupWords.inICloud("/Users/me/Pictures"))
}
