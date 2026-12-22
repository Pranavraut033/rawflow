// SPDX-License-Identifier: GPL-3.0-or-later
// The Details tab's description: one field changes, the rest of the record is sent as the core has it, a refused value
// rolls back, and a reply for another photo is dropped.
import Foundation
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

    // The photo changes before the save is refused: nothing shows on the new one but a message.
    async let left = model.saveInfo(.title, "late", of: "h")
    try await answer(pipe, client, .libraryInfoGet, record("newer"))
    model.hash = "other"
    let late = try #require(await pipe.nextSent())
    await client.receive(Serve.err(late.id, "E_ARG", "no"))
    #expect(await left == nil)
    #expect(app.toasts.count == 1)
}
