// SPDX-License-Identifier: GPL-3.0-or-later
// S10-A73: the Look tab's keyboard stops, and favourites from a preset card.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

private func entry(_ id: String) -> PresetEntry {
    PresetEntry(builtin: true, category: "night", hasLut: false, id: "\(id)@1.0.0", name: id, state: .ok, version: "1.0.0")
}

/// Strength is over the rest of the tab; without a preset it is off, and no stop stands in for it.
@Test @MainActor
func s10_a73_strength_is_the_first_stop_of_look() async throws {
    let (app, model, _) = try await editing()
    model.panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    #expect(model.panelTab == .look)
    #expect(model.panelStops.map(\.id) == ["notes"])
    model.doc = DocPath.set(model.doc, "preset", .string("a@1.0.0"))
    #expect(model.panelStops.map(\.id) == ["look", "notes"])
    #expect(PanelStops.control(from: nil, by: 1, in: model.panelStops) == PanelStop(section: "look", control: "strength"))
    withExtendedLifetime(app) {}
}

/// A favourite made in Edit joins the stored ones: the list is read first, and saved as the setting the shelves read.
@Test @MainActor
func s10_a73_a_favourite_joins_the_stored_list() async throws {
    let (app, _, serve) = try await editing()
    let presets = app.presetShelf
    func saved() -> [[String]] {
        serve.reqs(.settingsSet).filter { $0["key"]?.string == "favourite_presets" }.map {
            if case .array(let a)? = $0["value"] { a.compactMap(\.string) } else { [] }
        }
    }
    serve.refused = [.settingsGet]
    presets.toggleFavourite(entry("c"))
    await until("asked") { !serve.reqs(.settingsGet).isEmpty }
    #expect(saved().isEmpty && !presets.isFav(entry("c")), "a list that was never read is not replaced")
    serve.refused = []
    serve.answers[.settingsGet] = #"{"favourite_presets":["a","b"],"hidden_presets":["h"]}"#
    await presets.readLists()
    #expect(presets.isFav(entry("a")) && presets.isHidden(entry("h")))

    // Two quick changes are saved in their order; an answer that comes meanwhile is older than both.
    serve.held = [.settingsSet]
    presets.toggleFavourite(entry("c"))
    presets.toggleFavourite(entry("a"))
    #expect(presets.favs == ["b", "c"])
    await presets.readLists()
    #expect(presets.favs == ["b", "c"])
    await until("the first save") { saved().count == 1 }
    await serve.letGo(.settingsSet)
    await until("both saved") { saved().count == 2 }
    #expect(saved().last == ["b", "c"])
    #expect(serve.asked([.localSet, .localGet]).isEmpty)

    // A refused save takes the change back.
    serve.refused = [.settingsSet]
    presets.toggleFavourite(entry("d"))
    await until("taken back") { presets.favs == ["b", "c"] && saved().count == 3 }
    withExtendedLifetime(app) {}
}
