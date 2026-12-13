// SPDX-License-Identifier: GPL-3.0-or-later
// Colour tokens from design/themes.json (S14 §2.13 item 1, ENGINEERING §3.4). The file is read at run time from the
// app bundle (bundle.sh copies it into Contents/Resources); no hex value is written in Swift. The first slice has
// no theme picker, so the theme is the file's `default` ("darkroom/dark"); the variant follows the synced `theme`
// setting and the system appearance.
import Foundation

/// The token names of `themes.json`. Loading fails when the file's `tokens` list is not exactly these.
public enum Token: String, CaseIterable, Sendable {
    case bg
    case surface
    case line
    case text
    case muted
    case photoSurround = "photo-surround"
    case accent
    case onAccent = "on-accent"
    case info
    case warning
    case danger
    case dangerButton = "danger-button"
    case success
}

/// An sRGB colour with 8 bits per channel, as `#rrggbb` gives it.
public struct TokenColor: Equatable, Sendable {
    public let r: UInt8
    public let g: UInt8
    public let b: UInt8
}

/// A theme's three variants. High contrast exists only as a dark variant (`HANDOVER.md` "Theme switching").
public enum ThemeVariant: String, CaseIterable, Sendable {
    case dark
    case light
    case highContrast = "high-contrast"
}

public enum ThemeError: Error, Equatable {
    case notInBundle
    case unreadable(String)
    case tokenListMismatch
    case badDefault(String)
    case missingVariant(ThemeVariant)
    case missingToken(ThemeVariant, Token)
    case badHex(ThemeVariant, Token, String)
    case unknownSetting(String)
}

/// One theme's tokens, per variant.
public struct ThemePalette: Sendable {
    public let id: String
    private let palettes: [ThemeVariant: [Token: TokenColor]]

    /// The default theme of a `themes.json` file.
    public static func load(_ data: Data) throws(ThemeError) -> ThemePalette {
        let file: File
        do {
            file = try JSONDecoder().decode(File.self, from: data)
        } catch {
            throw .unreadable(String(describing: error))
        }
        guard Set(file.tokens) == Set(Token.allCases.map(\.rawValue)), file.tokens.count == Token.allCases.count
        else { throw .tokenListMismatch }
        // `default` is `<theme>/<variant>`. The variant half is checked but not kept: it is the fallback when the
        // system gives no appearance (HANDOVER.md:112), which macOS always gives.
        let parts = file.default.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, ThemeVariant(rawValue: String(parts[1])) != nil,
            let theme = file.themes.first(where: { $0.id == parts[0] })
        else { throw .badDefault(file.default) }

        var palettes: [ThemeVariant: [Token: TokenColor]] = [:]
        for variant in ThemeVariant.allCases {
            guard let values = theme.variants[variant.rawValue] else { throw .missingVariant(variant) }
            var palette: [Token: TokenColor] = [:]
            for token in Token.allCases {
                guard let hex = values[token.rawValue] else { throw .missingToken(variant, token) }
                guard let colour = parseHex(hex) else { throw .badHex(variant, token, hex) }
                palette[token] = colour
            }
            palettes[variant] = palette
        }
        return ThemePalette(id: theme.id, palettes: palettes)
    }

    /// The default theme of the bundle's `themes.json`.
    public static func loadFromBundle(_ bundle: Bundle = .main) throws(ThemeError) -> ThemePalette {
        guard let url = bundle.url(forResource: "themes", withExtension: "json") else { throw .notInBundle }
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch {
            throw .unreadable(String(describing: error))
        }
        return try load(data)
    }

    /// The variant for the synced `theme` setting (S09 §3.7: `system`, `light`, `dark` or `high-contrast`).
    /// `system` follows the colour scheme, and increased contrast selects high contrast; an explicit choice is kept,
    /// so `light` stays light under increased contrast (S14 §2.13 item 1).
    public static func variant(setting: String, systemIsDark: Bool, increasedContrast: Bool)
        throws(ThemeError) -> ThemeVariant
    {
        switch setting {
        case "system": increasedContrast ? .highContrast : (systemIsDark ? .dark : .light)
        case "light": .light
        case "dark": .dark
        case "high-contrast": .highContrast
        default: throw .unknownSetting(setting)
        }
    }

    /// A token's colour in `variant`.
    public func color(_ token: Token, in variant: ThemeVariant) -> TokenColor {
        // `load` is the only initialiser, and it stores every variant with every token or throws.
        palettes[variant]![token]!
    }

    private struct File: Decodable {
        let tokens: [String]
        let `default`: String
        let themes: [Entry]
    }

    private struct Entry: Decodable {
        let id: String
        let variants: [String: [String: String]]
    }

    private static func parseHex(_ hex: String) -> TokenColor? {
        let digits = Array(hex.utf8)
        guard digits.count == 7, digits.first == UInt8(ascii: "#"),
            digits.dropFirst().allSatisfy({ Character(Unicode.Scalar($0)).isHexDigit })
        else { return nil }
        func byte(_ at: Int) -> UInt8? {
            UInt8(String(decoding: digits[at..<at + 2], as: UTF8.self), radix: 16)
        }
        guard let r = byte(1), let g = byte(3), let b = byte(5) else { return nil }
        return TokenColor(r: r, g: g, b: b)
    }
}
