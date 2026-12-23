// SPDX-License-Identifier: GPL-3.0-or-later
// The Details tab's description: one field changes, the rest of the record is sent as the core has it, a refused value
// rolls back, and a reply for another photo is dropped.
import AppKit
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private func record(_ title: String, _ keywords: String = #"["sea"]"#) -> String {
    #"{"title":"\#(title)","caption":"c","keywords":\#(keywords),"creator":"me","copyright":"mine"}"#
}

@Test @MainActor
func description_saves_one_field_and_rolls_back() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    let model = app.edit
    model.hash = "h"
    _ = NSApplication.shared  // `go` asks it for the event under way
    app.go(.edit)
    model.panelTab = .details

    async let read: Void = model.loadInfo()
    try await answer(pipe, client, .libraryInfoGet, record("old"))
    await read
    #expect(model.info?.title == "old")

    // Shown at once; the other fields go as the core has them now; what is shown last is the core's own text.
    async let saved = model.saveInfo(.keywords, "sea, sand ,", of: "h")
    await until("the typed value shows") { model.info?.keywords.count == 2 }
    try await answer(pipe, client, .libraryInfoGet, record("newer"))
    let sent = try await answer(pipe, client, .libraryInfoSet, "null")
    guard case .object(let req) = sent, case .object(let info)? = req["info"] else {
        Issue.record("no record sent")
        return
    }
    #expect(info.count == 5 && info["title"] == .string("newer") && info["creator"] == .string("me"))
    try await answer(pipe, client, .libraryInfoGet, record("newer", #"["sea","sand"]"#))
    #expect(await saved == nil)
    #expect(model.info.map(InfoField.keywords.text) == "sea, sand")

    // Refused: the core's sentence comes back and the old value shows again.
    async let refused = model.saveInfo(.title, "too long", of: "h")
    try await answer(pipe, client, .libraryInfoGet, record("newer"))
    #expect(model.info?.title == "too long")
    let set = try #require(await pipe.nextSent())
    await client.receive(Serve.err(set.id, "E_ARG", "title: use at most 200 characters"))
    #expect(await refused == "title: use at most 200 characters")
    #expect(model.info?.title == "newer")
    #expect(model.refusedInfo[.title]?.text == "too long" && app.toasts.isEmpty)

    // Refused with the tab left: a message says so, and the text waits for the row to come back.
    model.panelTab = .look
    async let away = model.saveInfo(.title, "too long", of: "h")
    try await answer(pipe, client, .libraryInfoGet, record("newer"))
    let gone = try #require(await pipe.nextSent())
    await client.receive(Serve.err(gone.id, "E_ARG", "no"))
    #expect(await away == "no")
    #expect(model.refusedInfo[.title]?.text == "too long" && app.toasts.count == 1)

    // The photo changes before the save is refused: nothing shows on the new one but a message.
    async let left = model.saveInfo(.title, "late", of: "h")
    try await answer(pipe, client, .libraryInfoGet, record("newer"))
    model.hash = "other"
    let late = try #require(await pipe.nextSent())
    await client.receive(Serve.err(late.id, "E_ARG", "no"))
    #expect(await left == nil)
    #expect(app.toasts.count == 2)
}

private func photo(_ key: ItemKey, rating: Int) -> Item {
    Item(
        capturedAt: nil, edited: false, exportState: .exportStateLeft, flag: .none, key: key, kind: .raw, name: "a", offline: false,
        path: "/a", rating: rating, versions: nil)
}

@Test @MainActor
func open_photo_keeps_its_stars_through_hashing_and_filters() async throws {
    let (app, pipe, client, ring) = try await fakeApp()
    defer { withExtendedLifetime(ring) {} }
    // Opened before it was hashed: the list knows it by its hash now.
    app.edit.current = photo(.pending("/a"), rating: 0)
    app.items = [photo(.hash("h"), rating: 5)]
    #expect(app.edit.currentRating == 5)

    // Left out by the filter: the mark shows at once and goes back when it is refused.
    let open = photo(.hash("h"), rating: 1)
    app.edit.current = open
    app.items = []
    app.rate(3, targets: [open])
    #expect(app.edit.currentRating == 3)
    let set = try #require(await pipe.nextSent())
    await client.receive(Serve.err(set.id, "E_ARG", "no"))
    await until("the refused mark goes back") { app.edit.currentRating == 1 }
    for _ in 0..<2 { try await answerList(pipe, client) }
    await app.saving?.value

    // Saved: it stays, with nothing left unsaved.
    app.rate(4, targets: [open])
    try await answer(pipe, client, .librarySetRating, "null")
    for _ in 0..<2 { try await answerList(pipe, client) }
    await app.saving?.value
    #expect(app.unsaved.isEmpty && app.edit.currentRating == 4)
}

/// The grid's query and the folders, both empty.
private func answerList(_ pipe: FakeTransport, _ client: ServeClient) async throws {
    let sent = try #require(await pipe.nextSent())
    await client.receive(Serve.ok(sent.id, "[]"))
}
