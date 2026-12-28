// SPDX-License-Identifier: GPL-3.0-or-later
// The right panel's keyboard model (`design/BRAND.md`, "Keyboard"): what a key means, where the arrows go, and what a
// slider's text and value become.
import Foundation
import RawflowProtocol
import Testing

@testable import Rawflow
@testable import RawflowKit

@Test
func panel_keys_as_the_table_says() throws {
    func key(_ name: String) -> PanelKey? { PanelKey(KeyCombo(parsing: name)) }
    let table: [(String, PanelKey)] = [
        ("ArrowUp", .control(-1)), ("ArrowDown", .control(1)), ("ArrowLeft", .step(-1)), ("ArrowRight", .step(1)),
        ("Shift+ArrowLeft", .step(-10)), ("Shift+ArrowRight", .step(10)), ("Cmd+ArrowLeft", .step(-0.1)),
        ("Cmd+ArrowRight", .step(0.1)), ("Alt+ArrowUp", .section(-1)), ("Alt+ArrowDown", .section(1)),
        ("Enter", .enter), ("Backspace", .reset), ("0", .reset), ("N", .name), ("Escape", .leave), ("Tab", .region(backward: false)),
        ("Shift+Tab", .region(backward: true)), ("1", .tab(0)), ("3", .tab(2)), ("4", .tab(3)),
        ("5", .tab(4)), ("6", .tab(5)), ("7", .tab(6)),
    ]
    for (name, means) in table { #expect(key(name) == means, "\(name)") }
    // Menu keys, and combinations the table does not have, stay with whoever owns them.
    for name in ["Cmd+Z", "Cmd+0", "8", "9", "Alt+ArrowLeft", "Cmd+ArrowUp", "Shift+Cmd+ArrowLeft", "Shift+Enter", "Z"] {
        #expect(key(name) == nil, "\(name)")
    }
}

@Test
func digits_1_to_7_are_the_tools_in_order() {
    #expect(EditTool.allCases == [.fineTune, .look, .crop, .masks, .retouch, .history, .details])
    for i in EditTool.allCases.indices { #expect(PanelKey(KeyCombo(parsing: "\(i + 1)")) == .tab(i)) }
}

@Test
func panel_rows_are_listed_and_never_routed() throws {
    struct File: Decodable { let keys: [KeyRow], panel: [KeyRow] }
    let data = try repoFile("app/src/keys.json")
    let file = try JSONDecoder().decode(File.self, from: data)
    var router = try KeyRouter(data)
    let routed = Set(file.keys.flatMap(\.keys))
    #expect(file.panel.count >= 11)
    #expect(Set(router.rows.map(\.action)).count == router.rows.count)
    for row in file.panel {
        #expect(router.menuItems.first { $0.action == row.action }?.keyEquivalent == nil, "\(row.action)")
        for name in row.keys {
            #expect(PanelKey(KeyCombo(parsing: name)) != nil, "\(name)")
            // With a panel control focused the router stays out of it, so one press does one thing.
            #expect(router.route(KeyCombo(parsing: name), focus: .other, modalOpen: false, at: .now) == nil, "\(name)")
            // A ⌘ key would reach the menu before the panel.
            if name.contains("Cmd") { #expect(!routed.contains(name), "\(name)") }
        }
    }
}

@Test
func panel_arrows_cross_sections() {
    let all = [
        PanelStops(id: "light", controls: ["exposure", "contrast"]), PanelStops(id: "detail", controls: ["contrast"]),
        PanelStops(id: "history", controls: []),
    ]
    func at(_ section: String, _ control: String? = nil) -> PanelStop { PanelStop(section: section, control: control) }
    func go(_ from: PanelStop?, _ by: Int) -> PanelStop? { PanelStops.control(from: from, by: by, in: all) }
    #expect(go(nil, 1) == at("light", "exposure"))
    #expect(go(nil, -1) == nil)
    #expect(go(at("light", "exposure"), -1) == nil)
    #expect(go(at("light", "contrast"), 1) == at("detail", "contrast"))
    #expect(go(at("detail", "contrast"), -1) == at("light", "contrast"))
    // From a header: into its own section, or back into the one before.
    #expect(go(at("detail"), 1) == at("detail", "contrast"))
    #expect(go(at("detail"), -1) == at("light", "contrast"))
    // A section with nothing to stand on is met at its header.
    #expect(go(at("detail", "contrast"), 1) == at("history"))
    #expect(go(at("history"), 1) == nil)
    #expect(go(at("history"), -1) == at("detail", "contrast"))
    #expect(go(at("gone", "x"), 1) == at("light", "exposure"))

    func header(_ from: PanelStop?, _ by: Int) -> PanelStop? { PanelStops.header(from: from, by: by, in: all) }
    #expect(header(at("detail", "contrast"), -1) == at("detail"))
    #expect(header(at("detail"), -1) == at("light"))
    #expect(header(at("light", "exposure"), 1) == at("detail"))
    #expect(header(at("light"), -1) == nil)
    #expect(header(at("history"), 1) == nil)
    #expect(header(nil, 1) == at("light"))
}

@Test
func slider_text_shows_a_decimal_more_off_the_grid() {
    #expect(SliderText.format(12, step: 1) == "12")
    #expect(SliderText.format(12.3, step: 1) == "12.3")
    #expect(SliderText.format(-0.4, step: 1) == "-0.4")
    #expect(SliderText.format(-0.0, step: 1) == "0")
    #expect(SliderText.format(0.15, step: 0.05) == "0.15")
    #expect(SliderText.format(1, step: 0.05) == "1.00")
    #expect(SliderText.format(0.155, step: 0.05) == "0.155")
    #expect(SliderText.format(1.2, step: 0.1) == "1.2")
    #expect(SliderText.format(1.25, step: 0.1) == "1.25")
    // One more decimal at most in the panel; the field starts with all of them.
    #expect(SliderText.format(12.3456, step: 1) == "12.3")
    #expect(SliderText.full(12.3456, step: 1) == "12.3456")
    #expect(SliderText.full(12, step: 1) == "12")

    #expect(SliderText.number(" 12,5 ") == 12.5)
    #expect(SliderText.number("+1.25°") == 1.25)
    #expect(SliderText.number("80 %") == 80)
    #expect(SliderText.number("nan") == nil)
    #expect(SliderText.number("") == nil)
}

/// The apps behind `panelModel`, kept to the end of the run: an Edit model does not own its app, and its timers ask for it
/// after the test.
@MainActor private var apps: [AppModel] = []

/// An Edit model with the core's panel and an open photo, and no serve behind it.
@MainActor
private func panelModel() throws -> EditModel {
    let app = AppModel()
    apps.append(app)
    app.edit.panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    app.edit.current = Item(
        capturedAt: nil, edited: false, exportState: .changed, flag: .none, key: ItemKey.hash("h"), kind: .raw,
        name: "a.arw", offline: false, path: nil, rating: 0, versions: nil)
    app.edit.hash = "h"
    app.edit.panelTab = .fineTune
    return app.edit
}

@Test @MainActor
func slider_steps_and_typed_values_keep_their_decimals() throws {
    let model = try panelModel()
    let contrast = try #require(model.panel?.sections[0].controls.first { $0.id == "basic.contrast" })
    model.nudge(contrast, steps: 1)
    model.nudge(contrast, steps: 0.1)
    #expect(model.value(contrast) == 1.1)
    model.nudge(contrast, steps: 10)
    #expect(model.value(contrast) == 11.1)
    model.enter(contrast, 12.345)
    #expect(model.value(contrast) == 12.345)
    model.nudge(contrast, steps: -1)
    #expect(model.value(contrast) == 11.345)
    model.enter(contrast, 5000)
    #expect(model.value(contrast) == 100)
    // A drag keeps to the steps, an Option-drag to tenths.
    model.change(contrast, to: 20.26)
    #expect(model.value(contrast) == 20)
    model.change(contrast, to: 20.26, fine: true)
    #expect(model.value(contrast) == 20.3)

    model.nudgeGeometry("geometry.straighten", steps: 0.1, lo: -45, hi: 45, step: 0.1)
    #expect(model.geometryValue("geometry.straighten") == 0.01)
    model.typeGeometry("geometry.straighten", "1,257°", lo: -45, hi: 45, step: 0.1)
    #expect(model.geometryValue("geometry.straighten") == 1.257)
}

@Test @MainActor
func panel_stops_follow_what_the_panel_shows() throws {
    let model = try panelModel()
    // As drawn: the notes line, then the sections. Crop and Retouch have their own tools.
    #expect(model.panelStops.map(\.id) == ["notes", "light", "wb", "colour", "detail", "effects", "optics"])
    let light = model.panelStops[1]
    #expect(!light.controls.contains("auto"), "Auto is a button of the header")
    #expect(light.controls.last == SectionView.more)
    model.moreOpen.insert("light")
    #expect(model.panelStops[1].controls.last == "curve")
    // Only the open HSL tab's sliders are stops, after its tabs.
    model.moreOpen.insert("colour")
    let colour = try #require(model.panelStops.first { $0.id == "colour" }).controls
    let hsl = try #require(colour.firstIndex(of: "basic.hsl"))
    #expect(colour[hsl + 1] == "basic.hsl.red.h")
    #expect(!colour.contains("basic.hsl.red.s"))
    // Without its model Subject light's place has the button to Settings, which is a stop too.
    #expect(model.panelStops[1].controls.contains("normalize.subject_lift"))
    model.subjectModelAvailable = true
    #expect(model.panelStops[1].controls.contains("normalize.subject_lift"))
    // History is its own tab: its steps are the only stops there.
    model.panelTab = .history
    #expect(model.panelStops == [PanelStops(id: "history", controls: [])])
    // Before its description and facts are read, Details has the close-ups' loupe switch, the stars and the flag.
    model.panelTab = .details
    let about = PanelStops(id: DetailsPanel.description, controls: ["rating", "flag"])
    #expect(model.panelStops == [about, PanelStops(id: DetailsPanel.closeups, controls: ["loupe"])])
    model.closeupsOpen = false
    #expect(model.panelStops == [about, PanelStops(id: DetailsPanel.closeups, controls: [])])
}

/// S10-A76: colour grading shows Hue and Strength of the chosen tones and Balance; only those are stops.
@Test @MainActor
func s10_a76_grading_shows_the_chosen_tones() throws {
    let model = try panelModel()
    model.moreOpen.insert("colour")
    for (tone, name) in [("Shadows", "shadow"), ("Midtones", "midtone"), ("Highlights", "highlight")] {
        model.gradeTone = tone
        let stops = try #require(model.panelStops.first { $0.id == "colour" }).controls
        let at = try #require(stops.firstIndex(of: "basic.split_tone"))
        #expect(
            stops[(at + 1)...].prefix { $0.hasPrefix("basic.split_tone.") }
                == ["\(name)_hue", "\(name)_sat", "balance"].map { "basic.split_tone.\($0)" }[...])
    }
}

/// S10-A77: in black and white the mixer shows Luminance alone, says when a hidden hue or saturation acts and clears it
/// with Reset; the tab chosen before comes back with colour. A preset's black and white counts too, at full strength.
@Test @MainActor
func s10_a77_black_and_white_mix_is_the_mixers_luminance() throws {
    let model = try panelModel()
    model.moreOpen.insert("colour")
    let hsl = try #require(model.panel?.sections.flatMap(\.controls).first { $0.id == "basic.hsl" })
    guard case .hsl(let tabs) = hsl.kind else {
        Issue.record("not hsl")
        return
    }
    func stops() -> [String] {
        model.panelStops.first { $0.id == "colour" }?.controls.filter { $0.hasPrefix("basic.hsl") } ?? []
    }
    model.hslTabId = "s"
    #expect(stops().first == "basic.hsl" && stops().last == "basic.hsl.magenta.s")
    #expect(model.mixer(hsl) == hsl)
    model.doc = DocPath.set(model.doc, "basic.monochrome", .bool(true))
    let mix = model.mixer(hsl)
    let plain = model.mixNote(hsl)
    #expect(mix.label == "Black and white mix" && mix.id == "basic.hsl")
    #expect(stops() == tabs[2].controls.map(\.id) && !model.hasOwn(mix))
    model.enter(tabs[2].controls[5], -60)
    #expect(model.hasOwn(mix) && model.mixNote(hsl) == plain)
    model.enter(tabs[2].controls[5], 0)
    for hidden in tabs[...1] {
        model.enter(hidden.controls[5], 40)
        #expect(model.hasOwn(mix) && model.mixNote(hsl).contains("Reset clears them"), "\(hidden.id) acts unseen")
        model.reset(mix)
        #expect(!model.hasOwn(mix) && model.value(hidden.controls[5]) == 0 && model.mixNote(hsl) == plain)
    }
    model.doc = DocPath.set(model.doc, "basic.saturation", .number(-100))
    #expect(model.mixNote(hsl) == "Raise Saturation to use the mix")
    model.doc = DocPath.set(model.doc, "basic.monochrome", nil)
    #expect(model.hslTabId == "s" && stops().first == "basic.hsl")
    func preset(_ mono: Double) {
        model.fine = [
            "basic.monochrome": FineField(
                base: mono, blend: .max, live: false, offset: 0, own: nil, ownHi: 1, ownLo: 0, path: "basic.monochrome",
                seed: nil, shown: mono, unset: mono)
        ]
    }
    preset(1)
    #expect(stops() == tabs[2].controls.map(\.id))
    preset(0.2)
    #expect(stops().first == "basic.hsl" && model.mixer(hsl) == hsl, "mostly in colour")
}

/// S10-A71: Photo notes start closed and are met at their line; open, each "Go to" is a stop.
@Test @MainActor
func s10_a71_photo_notes_are_one_line_until_opened() throws {
    let model = try panelModel()
    func note(_ id: String, _ severity: Severity, _ control: String?) -> Note {
        Note(control: control, id: id, severity: severity, text: id)
    }
    model.notes = PhotoNotes(
        exposure: [note("dark", .info, "basic.exposure_ev"), note("clipped", .warn, "basic.highlights")],
        focus: [note("soft", .warn, nil)])
    #expect(model.notesShown.map(\.id) == ["clipped", "soft", "dark"], "warnings first")
    for tab in [PanelTab.look, .fineTune] {
        model.panelTab = tab
        model.openSections.remove(PhotoNotesFold.section)
        #expect(model.panelStops.first == PanelStops(id: "notes", controls: []))
        #expect(PanelStops.control(from: nil, by: 1, in: model.panelStops) == PanelStop(section: "notes"))
        model.openSections.insert(PhotoNotesFold.section)
        #expect(model.panelStops.first == PanelStops(id: "notes", controls: ["clipped", "dark"]))
    }
}

/// S10-A71: "Edited" and Reset follow the core's list, which is read whatever tab is open: Look and Details show it too.
@Test @MainActor
func s10_a71_edited_sections_and_preset_info_are_read_on_every_tab() async throws {
    let (app, model, serve) = try await editing()
    model.panelTab = .look
    #expect(!model.isEdited("light") && model.canReset(section: "light"), "an answer that never came takes no Reset away")
    let fixture = try repoFile("mac/Tests/Fixtures/fine_tune.json")
    serve.answers[.editFineTune] = String(decoding: fixture, as: UTF8.self)
    model.refreshFine()
    #expect(!model.canReset(section: "light"), "still reading")
    await until("read") { model.fineMeta != nil }
    #expect(["light", "wb", "colour", "detail"].filter(model.isEdited) == ["light", "colour"])
    #expect(["light", "wb", "colour", "detail"].filter(model.canReset(section:)) == ["light", "colour"])
    #expect(model.importantShown.map(\.value) == ["+0.0 EV"])
    withExtendedLifetime(app) {}
}

/// S10-A71: close-ups render on the photo's own lane, so nothing is asked for while their fold is not on screen.
@Test @MainActor
func s10_a71_close_ups_are_asked_for_only_in_details() async throws {
    let (app, model, serve) = try await editing()
    model.session = 1
    serve.answers[.previewFaces] = "[]"
    model.closeupsSoon()
    try await Task.sleep(for: .milliseconds(700))
    #expect(serve.asked([.previewFaces]).isEmpty)
    model.panelTab = .details
    for _ in 0..<100 where !model.facesKnown { try await Task.sleep(for: .milliseconds(50)) }
    #expect(serve.asked([.previewFaces]).count == 1)
    // Retouch takes the panel's place: an edit made in it asks for nothing.
    model.toggleRetouching()
    model.doc = DocPath.set(model.doc, "geometry.straighten", .number(2))
    model.docStamp += 1
    try await Task.sleep(for: .milliseconds(700))
    #expect(model.retouching && serve.asked([.previewFaces]).count == 1)
    withExtendedLifetime(app) {}
}

/// S10-A27: White balance, Detail, Effects and Optics always show everything, so nothing in them is offered to pin; the
/// last control before "More" is not offered to unpin.
@Test @MainActor
func pinning_is_offered_only_where_the_layout_can_change() throws {
    let model = try panelModel()
    let panel = try #require(model.panel)
    #expect(panel.sections.filter(SectionView.adapts).map(\.id) == ["light", "colour"])
    #expect(!model.canPin("basic.tint") && !model.canPin("basic.wb_preset"))
    #expect(model.canPin("basic.whites") && model.canPin("basic.hsl"))
    #expect(!model.canPin("detail.clarity") && !model.canPin("effects.fade") && !model.canPin("optics.distortion"))
    func colour(_ front: [String], _ more: [String]) {
        model.show(PanelState(notice: nil, sections: [SectionLayout(front: front, id: "colour", more: more)]))
    }
    colour(["basic.vibrance", "basic.saturation"], ["basic.hsl", "basic.split_tone", "basic.monochrome"])
    #expect(model.canPin("basic.vibrance") && model.canPin("basic.saturation") && model.canPin("basic.hsl"))
    colour(["basic.vibrance"], ["basic.saturation", "basic.hsl", "basic.split_tone", "basic.monochrome"])
    #expect(!model.canPin("basic.vibrance") && model.canPin("basic.saturation"))
}

/// S10-A75: raising a split saturation also writes the preset's hue; a Reset, or 0, leaves neither. A drag through 0 does not
/// lose the hue on its way.
@Test @MainActor
func s10_a75_a_split_saturation_back_at_zero_leaves_no_hue() async throws {
    let (app, model, serve) = try await editing()
    let panel = try JSONDecoder().decode(Panel.self, from: repoFile("mac/Tests/Fixtures/panel.json"))
    let split = try #require(panel.sections.flatMap(\.controls).first { $0.id == "basic.split_tone" })
    guard case .splitTone(let sliders) = split.kind else {
        Issue.record("not colour grading")
        return
    }
    let (hue, id) = ("basic.split_tone.shadow_hue", "basic.split_tone.shadow_sat")
    let sat = try #require(sliders.first { $0.id == id })
    let raised = FineField(
        base: 0, blend: .add, live: true, offset: 0, own: nil, ownHi: 100, ownLo: -100, path: id,
        seed: Seed(path: hue, value: 220), shown: 0, unset: 0)
    for back in [{ model.reset(sat) }, { model.enter(sat, 0) }] {
        model.doc = .object(["v": .int(2)])
        model.fine = [id: raised]
        model.enter(sat, 20)
        #expect(DocPath.get(model.doc, hue)?.number == 220)
        await model.commit()
        #expect(DocPath.get(model.doc, hue)?.number == 220, "kept while it is used")
        back()
        await model.commit()
        #expect(DocPath.get(model.doc, hue) == nil && !model.hasOwn(split))
        #expect(serve.reqs(.libraryCommit).last?["doc_json"]?.string?.contains("shadow_hue") == false)
    }
    model.fine = [id: raised]
    model.enter(sat, 20)
    model.fine = [:]  // the photo has its own hue now: nothing would write it again
    model.gesture(true)
    model.change(sat, to: 0)
    model.change(sat, to: 5)
    #expect(DocPath.get(model.doc, hue)?.number == 220)
    withExtendedLifetime(app) {}
}

/// A slider of a composite resets itself and leaves the others; the composite's own Reset takes them all.
@Test @MainActor
func a_composite_slider_resets_alone() throws {
    let model = try panelModel()
    let hsl = try #require(model.panel?.sections.flatMap(\.controls).first { $0.id == "basic.hsl" })
    guard case .hsl(let tabs) = hsl.kind else {
        Issue.record("not hsl")
        return
    }
    let (red, orange) = (tabs[0].controls[0], tabs[0].controls[1])
    #expect(!model.hasOwn(hsl))
    model.enter(red, 12)
    model.enter(orange, -7)
    model.reset(red)
    #expect(model.value(red) == 0 && model.value(orange) == -7 && model.hasOwn(hsl))
    model.reset(hsl)
    #expect(!model.hasOwn(hsl))
}
