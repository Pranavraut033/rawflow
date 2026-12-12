// SPDX-License-Identifier: GPL-3.0-or-later
// K7B: the in-memory edit (one observable per slider, so a drag re-renders one row) and undo.
import Foundation
import Observation

@Observable final class Ctl: Identifiable {
    let key: String, label: String, section: String
    let min: Double, max: Double, def: Double, step: Double
    var value: Double
    var id: String { key }

    init(_ section: String, _ label: String, _ key: String, _ min: Double, _ max: Double, _ def: Double, _ step: Double = 1) {
        self.section = section; self.label = label; self.key = key
        self.min = min; self.max = max; self.def = def; self.step = step; value = def
    }

    var decimals: Int { step >= 1 ? 0 : step >= 0.1 ? 1 : 2 }
    func snap(_ v: Double) -> Double { Swift.min(max, Swift.max(min, (v / step).rounded() * step)) }
}

private let hues = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"]

/// Panel order from controls.ts; ranges from core edit.rs.
private func table() -> [Ctl] {
    var c: [Ctl] = [
        Ctl("Light", "Exposure", "basic.exposure_ev", -3, 3, 0, 0.05),
        Ctl("Light", "Contrast", "basic.contrast", -100, 100, 0),
        Ctl("Light", "Highlights", "basic.highlights", -100, 100, 0),
        Ctl("Light", "Shadows", "basic.shadows", -100, 100, 0),
        Ctl("Light", "Whites", "basic.whites", -100, 100, 0),
        Ctl("Light", "Blacks", "basic.blacks", -100, 100, 0),
        Ctl("Light", "Midtone balance", "basic.skew", -100, 100, 0),
        Ctl("Colour", "Temperature", "basic.temp", -100, 100, 0),
        Ctl("Colour", "Vibrance", "basic.vibrance", -100, 100, 0),
        Ctl("Colour", "Tint", "basic.tint", -100, 100, 0),
        Ctl("Colour", "Saturation", "basic.saturation", -100, 100, 0),
    ]
    for (ch, word) in [("h", "hue"), ("s", "saturation"), ("l", "luminance")] {
        for h in hues {
            c.append(Ctl("Colour/HSL", "\(h.capitalized) \(word)", "basic.hsl.\(h).\(ch)", -100, 100, 0))
        }
    }
    c += [
        Ctl("Colour/Split toning", "Shadow hue", "basic.split_tone.shadow_hue", 0, 360, 0),
        Ctl("Colour/Split toning", "Shadow saturation", "basic.split_tone.shadow_sat", 0, 100, 0),
        Ctl("Colour/Split toning", "Highlight hue", "basic.split_tone.highlight_hue", 0, 360, 0),
        Ctl("Colour/Split toning", "Highlight saturation", "basic.split_tone.highlight_sat", 0, 100, 0),
        Ctl("Colour/Split toning", "Balance", "basic.split_tone.balance", -100, 100, 0),
        Ctl("Detail", "Sharpening amount", "detail.sharpen.amount", 0, 100, 0),
        Ctl("Detail", "Sharpening radius", "detail.sharpen.radius", 0.5, 3, 1, 0.1),
        Ctl("Detail", "Sharpening masking", "detail.sharpen.masking", 0, 100, 0),
        Ctl("Detail", "Noise reduction, luminance", "detail.nr.luma", 0, 100, 0),
        Ctl("Detail", "Noise reduction, colour", "detail.nr.color", 0, 100, 0),
        Ctl("Detail", "Clarity", "detail.clarity", -100, 100, 0),
        Ctl("Effects", "Vignette", "effects.vignette", -100, 100, 0),
        Ctl("Effects", "Grain amount", "effects.grain.amount", 0, 100, 0),
        Ctl("Effects", "Grain size", "effects.grain.size", 0.5, 4, 1, 0.1),
        Ctl("Effects", "Fade", "effects.fade", 0, 100, 0),
        Ctl("Geometry", "Straighten", "geometry.straighten", -45, 45, 0, 0.1),
        Ctl("Look", "Strength", "strength", 0, 1.5, 1, 0.01),
    ]
    return c
}

@Observable final class Edit {
    @ObservationIgnored let ctls = table()
    @ObservationIgnored private(set) lazy var byKey = Dictionary(uniqueKeysWithValues: ctls.map { ($0.key, $0) })
    var rotate = 0
    var flipH = false
    var flipV = false
    var mono = false
    var wb = "as_shot"
    var distortion = true

    func section(_ s: String) -> [Ctl] { ctls.filter { $0.section == s } }
    subscript(_ key: String) -> Ctl { byKey[key]! }

    /// The `set` object: only keys that differ from their default. Absent = reset, which is how
    /// sharpen radius/masking and grain size go back to "the preset's" (edit.rs prune rules).
    func wire() -> [String: Any] {
        var d: [String: Any] = [:]
        for c in ctls where c.value != c.def { d[c.key] = c.value }
        if rotate != 0 { d["geometry.rotate"] = rotate }
        if flipH { d["geometry.flip_h"] = true }
        if flipV { d["geometry.flip_v"] = true }
        if mono { d["basic.monochrome"] = true }
        if wb != "as_shot" { d["basic.wb_preset"] = wb }
        if !distortion { d["optics.distortion"] = false }
        return d
    }

    func load(_ d: [String: Any]) {
        for c in ctls { c.value = d[c.key] as? Double ?? c.def }
        rotate = d["geometry.rotate"] as? Int ?? 0
        flipH = d["geometry.flip_h"] as? Bool ?? false
        flipV = d["geometry.flip_v"] as? Bool ?? false
        mono = d["basic.monochrome"] as? Bool ?? false
        wb = d["basic.wb_preset"] as? String ?? "as_shot"
        distortion = d["optics.distortion"] as? Bool ?? true
    }
}

/// ponytail: in-memory undo per photo, reset on a photo switch; edits are never persisted.
@Observable final class History {
    struct Entry: Identifiable { let id: Int; let label: String; let at: Date; let doc: [String: Any] }
    var entries: [Entry] = []
    var cursor = -1

    func reset(_ doc: [String: Any]) { entries = [Entry(id: 0, label: "Opened", at: Date(), doc: doc)]; cursor = 0 }

    func push(_ label: String, _ doc: [String: Any]) {
        entries = Array(entries.prefix(cursor + 1))
        entries.append(Entry(id: entries.count, label: label, at: Date(), doc: doc))
        cursor = entries.count - 1
    }

    func step(_ by: Int) -> [String: Any]? {
        let to = cursor + by
        guard entries.indices.contains(to) else { return nil }
        cursor = to
        return entries[to].doc
    }
}
