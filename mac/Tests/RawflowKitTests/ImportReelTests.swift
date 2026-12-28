// SPDX-License-Identifier: GPL-3.0-or-later
// What the Import page may say of a photo (S15 E9): safe only once the core said checked or already, whatever comes first.
import RawflowProtocol
import Testing

@testable import RawflowKit

private func photo(_ name: String, _ day: String, already: Bool = false) -> CardPhoto {
    CardPhoto(already: already, bytes: 1, day: day, name: name, path: "/c/\(name)")
}

private func step(_ name: String, _ state: FileState, _ reason: String? = nil) -> FileStep {
    FileStep(hash: nil, path: "/c/\(name)", reason: reason, state: state, version: nil)
}

private let photos = [
    photo("A", "2026-12-09"), photo("B", "2026-12-09"), photo("C", "2026-12-09", already: true), photo("D", "2026-12-12"),
]

private func reel() -> ImportReel {
    var r = ImportReel()
    r.fill(photos)
    return r
}

@Test
func s15_e9_a_photo_is_safe_only_when_the_core_says_so() {
    var r = reel()
    // An estimate by name and size makes no photo clear.
    #expect(r.frames.allSatisfy { !$0.state.safe } && r.latest == nil)
    #expect(r.words(2) == "Photo 3, C: on the card; it looks like one you imported before")
    r.apply([step("A", .copied)])
    #expect(r.title(0..<3) == "Photos 1 to 3, 0 of 3 safe" && r.title(3..<4) == "Photo 4")
    #expect(!r.frames[0].state.safe && r.words(0) == "Photo 1, A: copied, not checked yet")
    // Checked can come without copied, and the core's order need not be the days'.
    r.apply([step("A", .checked), step("D", .checked), step("C", .already), step("B", .failed, "name_taken")])
    #expect(r.frames.map(\.state) == [.checked, .failed, .already, .checked] && r.latest == 1)
    #expect(r.count(0..<3) == "2 of 3 safe" && r.count(3..<4) == "1 safe")
}

@Test
func news_before_the_photos_is_kept_and_news_after_the_end_still_counts() {
    var r = ImportReel()
    r.apply([step("B", .copied), step("A", .checked)])
    #expect(r.frames.isEmpty)
    r.fill(photos)
    #expect(r.frames.map(\.state) == [.checked, .copied, .waiting, .waiting] && r.latest == 1)
    r.conflicts = []  // the report is there
    r.apply([step("B", .checked)])
    #expect(r.frames[1].state == .checked)
}

@Test
func a_taken_name_is_said_of_the_photo_or_of_its_camera_jpeg() {
    var r = reel()
    r.apply([step("A", .failed, "name_taken"), step("B", .failed, "name_taken"), step("D", .failed, "new_code")])
    #expect(r.why(0) == r.why(1) && !r.why(0).contains("name_taken") && r.why(3) == "Not copied")
    r.conflicts = ["/c/A", "/c/B.JPG"]
    #expect(r.why(0) == "Not copied: another photo has this name")
    #expect(r.why(1) == "Its camera JPEG was not copied: another file has this name")
}

@Test
func days_are_the_cards_and_pieces_do_not_mix_them() {
    let r = reel()
    #expect(r.days.map(\.title) == ["09 Dec 2026", "12 Dec 2026"] && r.days.map(\.frames) == [0..<3, 3..<4])
    #expect(r.pieces(of: 2).map(\.frames) == [0..<2, 2..<3, 3..<4])
    #expect(r.count(0..<3) == "3 photos" && r.count(3..<4) == "1 photo")
}
