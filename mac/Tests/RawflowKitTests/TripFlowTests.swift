// SPDX-License-Identifier: GPL-3.0-or-later
// The step bar's marks and buttons from the core's status (S13 §3.8).
import RawflowProtocol
import Testing

@testable import RawflowKit

private func status(
    _ next: TripStep, also: TripAlso? = nil, culled: Bool = true, edited: Int = 0, exported: Int = 0, changed: Int = 0,
    left: Int = 120, raws: Int = 0, exports: SavedCount = SavedCount(files: 0, saved: 0), freed: Bool = false,
    fromCard: Bool = true, edits: SavedCount = SavedCount(files: 0, saved: 0)
) -> TripStatus {
    TripStatus(
        also: also,
        backup: TripBackup(
            edits: edits, exports: exports, lastRun: nil, rawDests: [],
            raws: SavedCount(files: fromCard ? 120 : 0, saved: raws), videos: SavedCount(files: 0, saved: 0)),
        card: fromCard ? TripCard(freeable: 0, freeableBytes: 0, freed: freed, onCard: 0, present: true) : nil,
        changed: changed, culled: culled, edited: edited, exported: exported, exportsDirs: [], folder: 7,
        name: "Iceland", neverExported: left, next: next, photos: 120, rejects: 0, trip: fromCard ? "Iceland" : nil)
}

private func states(_ s: TripStatus) -> [FlowMark.State] { s.marks.map(\.state) }

@Test
func the_bar_shows_the_cores_next_step_as_the_current_one() {
    // Auto looks count as edits, so a trip just imported has no tick on Edit.
    let new = status(.cull, also: .edit, culled: false, edited: 120)
    #expect(states(new) == [.done, .current, .later, .later, .later, .later])
    #expect(new.marks.allSatisfy { $0.count == nil })

    let editing = status(.export, also: .backUp, edited: 41, exported: 12, left: 108)
    #expect(states(editing) == [.done, .done, .later, .current, .later, .later])
    #expect(editing.marks[2].count == FlowMark.Count(done: 41, total: 120))
    #expect(editing.marks[3].count == FlowMark.Count(done: 12, total: 120))
    #expect(editing.marks[3].spoken == "Export, now, 12 of 120")

    // RAWs saved before the export: the card can go, and Export stays open.
    let early = status(.freeCard, edited: 41, exported: 12, left: 108, raws: 120)
    #expect(states(early) == [.done, .done, .later, .later, .done, .current])
}

@Test
func a_complete_trip_has_every_tick_and_no_main_button() {
    let done = status(
        .done, also: .openExports, edited: 120, exported: 120, left: 0, raws: 120,
        exports: SavedCount(files: 120, saved: 0), freed: true)
    #expect(states(done).allSatisfy { $0 == .done })
    #expect(done.nextButton() == nil)
    #expect(done.alsoButton?.target == .exportsFolder)
}

@Test
func edits_made_after_the_backup_take_its_tick_away() {
    func trip(_ next: TripStep, edits saved: Int) -> TripStatus {
        status(
            next, edited: 120, exported: 120, left: 0, raws: 120, exports: SavedCount(files: 120, saved: 120),
            edits: SavedCount(files: 120, saved: saved))
    }
    #expect(states(trip(.done, edits: 120))[4] == .done && states(trip(.done, edits: 110))[4] == .later)
    #expect(trip(.freeCard, edits: 120).chips().map(\.label) == ["Card can be freed", "Backed up"])
    #expect(trip(.freeCard, edits: 110).chips().map(\.label) == ["Card can be freed"])
}

@Test
func the_folder_that_holds_all_the_photos() {
    let folders = [(1, "/p"), (2, "/p/Rome"), (3, "/q/")].map { Folder(id: $0.0, offline: false, path: $0.1, pending: 0, photos: 1) }
    #expect(folders.holding(["/p/Rome/a.nef", "/p/Rome/b/c.nef"]) == 2)
    #expect(folders.holding(["/p/Rome2/a.nef"]) == 1 && folders.holding(["/q/a.nef"]) == 3)
    #expect(folders.holding(["/p/a.nef", "/q/a.nef"]) == nil)
    #expect(folders.holding(["/p/a.nef", "/x/a.nef"]) == nil && folders.holding([]) == nil)
}

@Test
func an_added_folder_has_no_card_steps() {
    let folder = status(.edit, also: .backUp, fromCard: false)
    #expect(folder.marks.map(\.step) == [.edit, .export, .backUp])
    #expect(folder.marks.map(\.state) == [.current, .later, .later])
}

@Test
func the_buttons_after_an_export_follow_the_core() {
    let all = status(.backUp, exported: 120, left: 0, exports: SavedCount(files: 120, saved: 0))
    #expect(all.nextButton(afterExport: true) == FlowButton(label: "Back up RAWs and exports", target: .step(.backUp)))
    #expect(all.alsoButton == nil)

    let some = status(.export, also: .backUp, exported: 29, changed: 1, left: 90)
    #expect(some.notExported == 91)
    #expect(some.nextButton(afterExport: true) == FlowButton(label: "Continue editing", target: .step(.edit)))
    #expect(some.nextButton() == FlowButton(label: "Export photos", target: .step(.export)))
    #expect(some.alsoButton == FlowButton(label: "Back up now", target: .step(.backUp)))
}

@Test
func a_trip_shows_its_next_step_and_at_most_one_more_fact() {
    func words(_ s: TripStatus) -> [String] { s.chips().map(\.label) }
    #expect(words(status(.cull, also: .edit, culled: false, edited: 120)) == ["To cull"])
    #expect(words(status(.edit, raws: 120)) == ["To edit", "Backed up"])
    #expect(words(status(.export, exported: 29, changed: 1, left: 90)) == ["91 to export"])
    #expect(words(status(.freeCard, exported: 12, left: 108, raws: 120)) == ["Card can be freed", "108 to export"])
    let saved = SavedCount(files: 120, saved: 120)
    #expect(words(status(.freeCard, exported: 120, left: 0, raws: 120, exports: saved)) == ["Card can be freed", "Backed up"])
    // The exports are not saved yet, so it does not also say "Backed up".
    let exports = SavedCount(files: 120, saved: 0)
    #expect(words(status(.backUp, exported: 120, left: 0, raws: 120, exports: exports)) == ["To back up"])
    #expect(words(status(.done, exported: 120, left: 0, raws: 120, exports: saved, freed: true)) == ["Done"])
}

@Test
func hidden_backing_up_leaves_no_step_word_or_button_of_it() {
    func seen(_ s: TripStatus) -> TripStatus { s.withoutBackingUp }
    // Everything is exported: what is left would only be the backup or the card.
    for next in [TripStep.backUp, .freeCard] {
        let s = seen(status(next, exported: 120, left: 0, raws: 120))
        #expect(s.next == .done && s.nextButton(afterExport: true) == nil && s.alsoButton == nil)
        #expect(s.chips(backingUp: false).map(\.label) == ["Done"])
    }
    // Nobody worked on it yet: the photos come first.
    let early = seen(status(.freeCard, culled: false, raws: 120))
    #expect(early.next == .cull && early.also == .edit)
    #expect(seen(status(.freeCard, raws: 120)).next == .edit)
    // Every other step is the core's own.
    let export = seen(status(.export, also: .backUp, exported: 29, left: 91, raws: 120))
    #expect(export.next == .export && export.alsoButton == nil)
    #expect(export.chips().map(\.label) == ["91 to export", "Backed up"])
    #expect(export.chips(backingUp: false).map(\.label) == ["91 to export"])
    #expect(FlowStep.allCases.filter(\.backsUp) == [.backUp, .freeCard])
}
