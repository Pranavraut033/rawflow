// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A17: the theme loads from design/themes.json and resolves the appearance.
import Foundation
import Testing

@testable import RawflowKit

@Test
func s14_a17_theme_tokens_per_appearance() throws {
    let data = try repoFile("design/themes.json")
    let theme = try ThemePalette.load(data)
    #expect(theme.id == "darkroom")
    // The loader follows `default`, not the first theme; a malformed `default` is refused.
    func withDefault(_ value: String) throws -> Data {
        var json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        json["default"] = value
        return try JSONSerialization.data(withJSONObject: json)
    }
    #expect(try ThemePalette.load(withDefault("studio/light")).id == "studio")
    #expect(throws: ThemeError.badDefault("studio")) { try ThemePalette.load(withDefault("studio")) }
    #expect(throws: ThemeError.badDefault("nosuch/dark")) { try ThemePalette.load(withDefault("nosuch/dark")) }
    #expect(throws: ThemeError.badDefault("studio/sepia")) { try ThemePalette.load(withDefault("studio/sepia")) }

    #expect(try ThemePalette.variant(setting: "system", systemIsDark: true, increasedContrast: false) == .dark)
    #expect(try ThemePalette.variant(setting: "system", systemIsDark: false, increasedContrast: false) == .light)
    #expect(try ThemePalette.variant(setting: "system", systemIsDark: false, increasedContrast: true) == .highContrast)
    #expect(try ThemePalette.variant(setting: "system", systemIsDark: true, increasedContrast: true) == .highContrast)
    #expect(try ThemePalette.variant(setting: "light", systemIsDark: true, increasedContrast: true) == .light)
    #expect(try ThemePalette.variant(setting: "dark", systemIsDark: false, increasedContrast: false) == .dark)
    #expect(try ThemePalette.variant(setting: "high-contrast", systemIsDark: false, increasedContrast: false) == .highContrast)
    #expect(throws: ThemeError.unknownSetting("sepia")) {
        try ThemePalette.variant(setting: "sepia", systemIsDark: true, increasedContrast: false)
    }

    // Every token resolves to its themes.json value, read here independently of the loader.
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let themes = try #require(json["themes"] as? [[String: Any]])
    let darkroom = try #require(themes.first { $0["id"] as? String == "darkroom" })
    let variants = try #require(darkroom["variants"] as? [String: [String: String]])
    for variant in ThemeVariant.allCases {
        let values = try #require(variants[variant.rawValue])
        #expect(values.count == Token.allCases.count)
        for token in Token.allCases {
            let c = theme.color(token, in: variant)
            let hex = String(format: "#%02x%02x%02x", c.r, c.g, c.b)
            #expect(hex == values[token.rawValue]?.lowercased(), "\(variant) \(token)")
        }
        let surround = theme.color(.photoSurround, in: variant)
        #expect(surround.r == surround.g && surround.g == surround.b, "\(variant) photo-surround")
    }

    // A file that lacks a token is refused, not filled in.
    var broken = json
    var brokenThemes = themes
    var brokenVariants = variants
    brokenVariants["light"]?["muted"] = nil
    brokenThemes[0]["variants"] = brokenVariants
    broken["themes"] = brokenThemes
    #expect(throws: ThemeError.missingToken(.light, .muted)) {
        try ThemePalette.load(JSONSerialization.data(withJSONObject: broken))
    }
}
