// SPDX-License-Identifier: GPL-3.0-or-later
// Key routing from app/src/keys.json (S10 §2.5, S14 §2.13 item 5). The router is plain data in, action name out,
// so tests run it without a window. The app feeds it from `.onKeyPress` on the focused canvas or filmstrip and from
// its menu items; `menuItems` says which keys may be menu key equivalents (⌘ combinations only).
import Foundation

/// A key with its modifiers. `key` is one character in lower case (`z`, `?`, `+`, `\`) or a named key as
/// `keys.json` writes it (`ArrowLeft`, `Enter`, `Backspace`).
public struct KeyCombo: Hashable, Sendable {
    public let key: String
    public let command: Bool
    public let shift: Bool
    public let option: Bool
    public let control: Bool

    public init(key: String, command: Bool = false, shift: Bool = false, option: Bool = false, control: Bool = false) {
        self.key = key.count == 1 ? key.lowercased() : key
        self.command = command
        self.shift = shift
        self.option = option
        self.control = control
    }

    /// `keys.json` form: `Shift+Cmd+Z`, `Alt+ArrowLeft`, `Ctrl+1`, `Cmd+Plus` (`+`), `?`.
    init(parsing text: String) {
        let parts = text.split(separator: "+", omittingEmptySubsequences: false).map(String.init)
        let mods = parts.dropLast()
        let raw = parts.last ?? ""
        self.init(
            key: raw == "Plus" ? "+" : raw, command: mods.contains("Cmd"), shift: mods.contains("Shift"),
            option: mods.contains("Alt"), control: mods.contains("Ctrl"))
    }

    /// ⌘Z, ⌘A, ⌘C, ⌘V and ⌘X, with or without ⇧: keys a focused text field keeps (S10-A32).
    var fieldOwns: Bool {
        command && !option && ["z", "a", "c", "v", "x"].contains(key)
    }

    /// The standard edit a text field runs for this key, when it is one the field keeps and has one.
    var fieldEdit: FieldEdit? {
        guard fieldOwns else { return nil }
        switch (key, shift) {
        case ("z", false): return .undo
        case ("z", true): return .redo
        case ("a", false): return .selectAll
        case ("c", false): return .copy
        case ("v", false): return .paste
        case ("x", false): return .cut
        default: return nil
        }
    }

    /// A one-character key that is neither a letter nor a digit (`?`, `+`, `\`): shift is part of typing it, so it
    /// is not compared.
    var isSymbol: Bool {
        key.count == 1 && !key.allSatisfy { $0.isLetter || $0.isNumber }
    }
}

/// A text field's standard edit. The app maps it to the responder action (`undo:`, `redo:`, `selectAll:`, `copy:`,
/// `paste:`, `cut:`) and sends that to the first responder, so RawflowKit holds no AppKit.
public enum FieldEdit: Equatable, Sendable {
    case undo, redo, selectAll, copy, paste, cut
}

/// What a menu item does (`KeyRouter.menu`).
public enum MenuRoute: Equatable, Sendable {
    /// Run the app's action.
    case run
    /// Give the press to the focused text field as its standard edit.
    case toField(FieldEdit)
    /// Nothing runs.
    case ignore
}

/// What has keyboard focus when a key arrives.
public enum KeyFocus: Sendable {
    case textField
    case canvas
    case filmstrip
    /// Library's photo grid.
    case grid
    /// Any other control: a slider, a button, a switch. The right panel's own keys are `PanelKey`.
    case other
}

/// What a key does while the right panel has the focus: one model for every control (`design/BRAND.md`, "Keyboard").
/// The router never routes these, so a press runs once: the panel takes what moves the focus, the control the rest.
public enum PanelKey: Equatable, Sendable {
    /// ↑ ↓: the control before (-1) or after (1) this one.
    case control(Int)
    /// ← →: steps to change by; ten with ⇧, a tenth with ⌘. A header closes (below 0) or opens.
    case step(Double)
    /// ⌥↑ ⌥↓: the section header before or after.
    case section(Int)
    /// Return: type a value, or press.
    case enter
    /// Backspace or 0.
    case reset
    /// N: type a name for a History step.
    case name
    /// Esc: back to the photo.
    case leave
    /// Tab, ⇧Tab: the next or previous region.
    case region(backward: Bool)
    /// 1 to 7: a tool, in the order of its column, counted from 0.
    case tab(Int)

    public init?(_ press: KeyCombo) {
        if press.control { return nil }
        let bare = !press.command && !press.option && !press.shift
        switch press.key {
        case "ArrowLeft", "ArrowRight":
            guard !press.option, !(press.command && press.shift) else { return nil }
            self = .step((press.key == "ArrowLeft" ? -1 : 1) * (press.shift ? 10 : press.command ? 0.1 : 1))
        case "ArrowUp", "ArrowDown":
            guard !press.command, !press.shift else { return nil }
            let by = press.key == "ArrowUp" ? -1 : 1
            self = press.option ? .section(by) : .control(by)
        case "Tab" where !press.command && !press.option: self = .region(backward: press.shift)
        case "Enter" where bare: self = .enter
        case "Escape" where bare: self = .leave
        case "Backspace" where bare, "0" where bare: self = .reset
        case "N" where bare, "n" where bare: self = .name
        case let digit where bare:
            guard let n = Int(digit), (1...EditTool.allCases.count).contains(n) else { return nil }
            self = .tab(n - 1)
        default: return nil
        }
    }
}

/// One row of `keys.json`.
public struct KeyRow: Decodable, Equatable, Sendable {
    public let action: String
    public let keys: [String]
    public let label: String
    public let menu: String
    public let accelerator: Bool
}

/// A menu item for a key row. `keyEquivalent` is set only for the ⌘ combinations of `keys`; a bare or panel key is menu text only, never a
/// key equivalent, because a key equivalent would take it from text fields (S14 §2.13 item 5).
public struct KeyMenuItem: Equatable, Sendable {
    public let action: String
    public let label: String
    public let menu: String
    public let shown: [String]
    public let keyEquivalent: KeyCombo?
}

/// A routed press: the action, and the `keys.json` key that matched (the digit of `photo.rate`, the arrow of
/// `view.pan`).
public struct KeyHit: Equatable, Sendable {
    public let action: String
    public let key: String
}

public enum KeyRouterError: Error, Equatable {
    case notInBundle
    case unreadable(String)
}

public struct KeyRouter: Sendable {
    /// A press that arrives by both paths (key and menu) inside this window runs once (`keys.ts:113`).
    public static let samePress: Duration = .milliseconds(100)
    /// Crop & rotate tool modal actions routed from bare Return and Esc.
    public static let cropConfirm = "crop.confirm"
    public static let cropCancel = "crop.cancel"
    /// The retouch tool's, from bare Return, Esc and Backspace.
    public static let retouchDone = "retouch.done"
    public static let retouchCancel = "retouch.cancel"
    public static let retouchRemove = "retouch.remove"
    /// The Masks tool's, from the same keys.
    public static let masksDone = "masks.done"
    public static let masksCancel = "masks.cancel"
    public static let masksRemove = "masks.remove"

    /// Every row, for the menus and the shortcut sheet: the routed `keys`, then the right panel's own (`PanelKey`), which
    /// reuse keys of the photo and are never routed.
    public let rows: [KeyRow]
    private let combos: [(hit: KeyHit, combo: KeyCombo)]
    private var last: (action: String, viaMenu: Bool, at: ContinuousClock.Instant)?

    public init(_ data: Data) throws(KeyRouterError) {
        struct File: Decodable { let keys: [KeyRow], panel: [KeyRow] }
        let file: File
        do {
            file = try JSONDecoder().decode(File.self, from: data)
        } catch {
            throw .unreadable(String(describing: error))
        }
        rows = file.keys + file.panel
        combos = file.keys.flatMap { row in
            row.keys.map { (KeyHit(action: row.action, key: $0), KeyCombo(parsing: $0)) }
        }
    }

    public static func loadFromBundle(_ bundle: Bundle = .main) throws(KeyRouterError) -> KeyRouter {
        guard let url = bundle.url(forResource: "keys", withExtension: "json") else { throw .notInBundle }
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch {
            throw .unreadable(String(describing: error))
        }
        return try KeyRouter(data)
    }

    public var menuItems: [KeyMenuItem] {
        rows.map { row in
            let first = row.keys.first.map { KeyCombo(parsing: $0) }
            return KeyMenuItem(
                action: row.action, label: row.label, menu: row.menu, shown: row.keys,
                keyEquivalent: row.accelerator ? first : nil)
        }
    }

    /// The action a key press runs, with its `keys.json` key, or nil when the key is not the app's here:
    /// - nothing fires while a modal is open (S10-A48);
    /// - a ⌃ combination is the app's only when `keys.json` has it (⌃1 to ⌃5), and then from any focus but a text field;
    /// - in a text field bare keys type, and ⌘Z, ⇧⌘Z, ⌘A, ⌘C, ⌘V and ⌘X stay with the field (S10-A32);
    /// - while `cropping` is true, bare Esc cancels (`cropCancel`) and bare Enter confirms (`cropConfirm`) from any
    ///   non-text-field focus; while `retouching`, those two end that tool and bare Backspace removes a spot;
    ///   while `masking`, the same for a mask;
    /// - every other key without ⌘ acts only on the canvas, the filmstrip or Library's grid, where the app handles
    ///   it with `.onKeyPress` (S14 §2.13 item 5). So a focused slider keeps its keys (`PanelKey`; S14 §2.13
    ///   item 6);
    /// - a key and its menu item within `samePress` run once.
    public mutating func route(
        _ press: KeyCombo, focus: KeyFocus, modalOpen: Bool, cropping: Bool = false, retouching: Bool = false,
        masking: Bool = false,
        at now: ContinuousClock.Instant
    ) -> KeyHit? {
        if modalOpen { return nil }
        if focus == .textField && (!press.command || press.fieldOwns) { return nil }
        if press.control {
            guard let hit = match(press) else { return nil }
            return fresh(hit.action, viaMenu: false, at: now) ? hit : nil
        }
        if cropping, !press.command, !press.option, !press.shift {
            if press.key == "Escape" {
                return fresh(Self.cropCancel, viaMenu: false, at: now)
                    ? KeyHit(action: Self.cropCancel, key: "Escape") : nil
            }
            if press.key == "Enter" {
                return fresh(Self.cropConfirm, viaMenu: false, at: now)
                    ? KeyHit(action: Self.cropConfirm, key: "Enter") : nil
            }
        }
        if retouching || masking, !press.command, !press.option, !press.shift {
            let own =
                masking
                ? ["Escape": Self.masksCancel, "Enter": Self.masksDone, "Backspace": Self.masksRemove]
                : ["Escape": Self.retouchCancel, "Enter": Self.retouchDone, "Backspace": Self.retouchRemove]
            if let action = own[press.key] {
                return fresh(action, viaMenu: false, at: now) ? KeyHit(action: action, key: press.key) : nil
            }
        }
        if !press.command && focus != .canvas && focus != .filmstrip && focus != .grid { return nil }
        guard let hit = match(press) else { return nil }
        return fresh(hit.action, viaMenu: false, at: now) ? hit : nil
    }

    /// What a menu item does. A ⌘ key equivalent arrives here, not through `route`, and AppKit gives it to the menu
    /// before the focused text field, so the same rules apply here:
    /// - nothing while a modal is open;
    /// - with a text field focused, an action whose key the field keeps (⌘Z and the rest, S10-A32) goes to the
    ///   field: `.toField` names the field's standard edit, which the app sends to the first responder, or
    ///   `.ignore` when the key has none (⇧⌘A, ⇧⌘V). A click on the menu item does the same;
    /// - otherwise the action runs, unless its key ran it within `samePress`.
    /// A press given to the field never enters the same-press check.
    public mutating func menu(
        _ action: String, focus: KeyFocus, modalOpen: Bool, at now: ContinuousClock.Instant
    ) -> MenuRoute {
        if modalOpen { return .ignore }
        if focus == .textField, let kept = combos.first(where: { $0.hit.action == action && $0.combo.fieldOwns }) {
            return kept.combo.fieldEdit.map(MenuRoute.toField) ?? .ignore
        }
        return fresh(action, viaMenu: true, at: now) ? .run : .ignore
    }

    private func match(_ press: KeyCombo) -> KeyHit? {
        combos.first { _, combo in
            combo.key == press.key && combo.command == press.command && combo.option == press.option
                && combo.control == press.control && (combo.isSymbol || combo.shift == press.shift)
        }?.hit
    }

    private mutating func fresh(_ action: String, viaMenu: Bool, at now: ContinuousClock.Instant) -> Bool {
        let duplicate =
            last.map { $0.action == action && $0.viaMenu != viaMenu && now - $0.at < Self.samePress } ?? false
        last = (action, viaMenu, now)
        return !duplicate
    }
}

extension KeyMenuItem {
    /// What the mouse does in Edit and no menu shows. For the shortcut sheet only: these are not keys.
    public static let mouse = [
        ("mouse.before", "Press and hold", "On the photo at Fit: before your edits, until you let go"),
        ("mouse.zoom", "Double-click", "On the photo: 100 % at that point, and back to Fit"),
        ("mouse.favourite", "Right-click", "On a preset: add to or remove from favourites"),
    ].map { KeyMenuItem(action: $0, label: $2, menu: "", shown: [$1], keyEquivalent: nil) }

    /// A `keys.json` key as people read it: "Shift+Cmd+Z" as "⇧⌘Z", "ArrowLeft" as "←" (Tauri `showKey`).
    public static func symbols(_ key: String) -> String {
        [("Ctrl+", "⌃"), ("Shift+", "⇧"), ("Alt+", "⌥"), ("Cmd+", "⌘"), ("Plus", "+"), ("ArrowLeft", "←"),
         ("ArrowRight", "→"), ("ArrowUp", "↑"), ("ArrowDown", "↓")]
            .reduce(key) { $0.replacingOccurrences(of: $1.0, with: $1.1) }
    }
}
