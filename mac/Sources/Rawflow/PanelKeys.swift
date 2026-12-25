// SPDX-License-Identifier: GPL-3.0-or-later
// The keyboard in the right panel: its focus values, panel stops, row focus and key helpers.
import RawflowKit
import SwiftUI

// MARK: The keyboard in the right panel (`PanelKey`, `PanelStops`)

extension KeyCombo {
    /// A press as `keys.json` writes it.
    init(_ press: KeyPress) {
        let key =
            switch press.key {
            case .leftArrow: "ArrowLeft"
            case .rightArrow: "ArrowRight"
            case .upArrow: "ArrowUp"
            case .downArrow: "ArrowDown"
            case .return: "Enter"
            case .escape: "Escape"
            case .delete: "Backspace"
            case .tab, EditView.backTab: "Tab"
            default: press.characters
            }
        self.init(
            key: key, command: press.modifiers.contains(.command),
            shift: press.modifiers.contains(.shift) || press.key == EditView.backTab,
            option: press.modifiers.contains(.option), control: press.modifiers.contains(.control))
    }
}

private struct PanelFocusKey: EnvironmentKey {
    static var defaultValue: FocusState<PanelStop?>.Binding? { nil }
}

private struct PanelSectionKey: EnvironmentKey {
    static let defaultValue = "look"
}

extension EnvironmentValues {
    /// Where the keyboard stands in the panel, for the rows that can take it.
    var panelFocus: FocusState<PanelStop?>.Binding? {
        get { self[PanelFocusKey.self] }
        set { self[PanelFocusKey.self] = newValue }
    }
    /// The panel section a row is in.
    var panelSection: String {
        get { self[PanelSectionKey.self] }
        set { self[PanelSectionKey.self] = newValue }
    }
}

private struct PanelStopModifier: ViewModifier {
    let control: String?
    let ring: Tokens?
    @Environment(\.panelFocus) private var focus
    @Environment(\.panelSection) private var section

    func body(content: Content) -> some View {
        let stop = PanelStop(section: section, control: control)
        Group {
            if let focus {
                if let ring { content.rowFocus(focus, equals: stop, tokens: ring) } else { content.focused(focus, equals: stop) }
            } else {
                content
            }
        }
        .id(stop)
    }
}

extension View {
    /// A place of `EditModel.panelStops` (nil: the section's header). `ring` makes the view itself take the focus and draw
    /// the ring; leave it out for what does both already (`KitSlider`, `PanelSectionHeader`).
    func panelStop(_ control: String?, ring: Tokens? = nil) -> some View {
        modifier(PanelStopModifier(control: control, ring: ring))
    }

    /// Takes the focus for a row of native controls, which take it only with Full Keyboard Access on, and draws the ring
    /// round the row. The focus sits behind the row, so its buttons do not each draw their own.
    func rowFocus<Stop: Hashable>(
        _ focus: FocusState<Stop?>.Binding, equals stop: Stop, tokens: Tokens
    ) -> some View {
        background { Color.clear.focusable().focused(focus, equals: stop).focusEffectDisabled().accessibilityHidden(true) }
            .overlay { FocusRingShape(on: focus.wrappedValue == stop, tokens: tokens).padding(.horizontal, -Scale.Space.xs) }
    }

    /// Runs `act` for a panel key; false passes the press on. The panel has had it first (`PanelView.key`).
    func onPanelKey(_ act: @escaping (PanelKey) -> Bool) -> some View {
        onKeyPress { press in PanelKey(KeyCombo(press)).map(act) == true ? .handled : .ignored }
    }

    /// The keys of a header: ← closes, → opens, Return does the other. A key never animates it.
    func foldKeys(_ open: Binding<Bool>) -> some View {
        onPanelKey { key in
            switch key {
            case .step(let by) where abs(by) == 1: open.wrappedValue = by > 0
            case .enter: open.wrappedValue.toggle()
            default: return false
            }
            return true
        }
    }
}

extension EditModel {
    func open(_ section: String) -> Binding<Bool> {
        Binding(
            get: { self.openSections.contains(section) },
            set: { if $0 { self.openSections.insert(section) } else { self.openSections.remove(section) } })
    }
}
