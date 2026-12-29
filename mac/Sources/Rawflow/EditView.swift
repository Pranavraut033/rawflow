// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view (S15 §3.1): the photo, the open tool's panel, the column of tools, and the filmstrip. The right side
// changes the photo, the window's toolbar (`EditBar`) changes the view, and nothing lies on the photo but the handles of
// the open tool. The toolbar, footer and start-up states are the shell's (`Shell.swift`).
import AppKit
import RawflowKit
import SwiftUI

struct EditView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let policy: UIPolicy
    @FocusState private var focus: FocusStop?

    /// The stops this view has now: the top bar is the window toolbar.
    private var present: Set<FocusStop> {
        // ponytail: help line is not a stop until the accessibility pass (owner, 2026-12-13).
        var stops: Set<FocusStop> = [.photo, .toolStrip, .filmstrip]
        if model.current != nil, model.cropping || model.toolOpen || model.panel != nil { stops.insert(.rightPanel) }
        return stops
    }

    var body: some View {
        // Regions are declared in `UIPolicy.focusOrder`, each a focus section; Tab moves between them by that order
        // (`tab`), and arrows move inside one.
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                CanvasView(model: model, tokens: tokens, policy: policy, focus: $focus, tab: tab)
                    .focusSection()
                divider
                rightPanel
                    .frame(width: PanelView.width)
                    .background(Backdrop(region: .rightPanel, policy: policy, tokens: tokens))
                    .focusSection()
                divider
                ToolColumn(model: model, tokens: tokens, focus: $focus, tab: tab)
                    .frame(width: ToolColumn.width)
                    .background(Backdrop(region: .tools, policy: policy, tokens: tokens))
                    .focusSection()
            }
            divider
            VStack(spacing: 0) {
                StripLine(model: model, tokens: tokens)
                FilmstripView(model: model, tokens: tokens, focus: $focus, tab: tab).frame(height: FilmstripView.height)
            }
            .background(Backdrop(region: .filmstrip, policy: policy, tokens: tokens))
            .focusSection()
        }
        .versionQuestions(model)
        .preferSheet(model, tokens)
        .sheet(isPresented: Binding(get: { model.app.pasting }, set: { model.app.pasting = $0 })) {
            PasteSheet(
                initial: model.app.pasteGroups, tokens: tokens,
                action: model.app.pasteMode == .apply ? "Apply to \(AppModel.photos(model.app.editTargets.count))" : "Paste",
                history: model.app.pasteMode == .paste ? model.app.clipboard : [],
                historyError: model.app.clipboardError,
                onTogglePin: { model.app.toggleClipboardPin(at: $0) },
                onRemove: { model.app.removeClipboardEntry(at: $0) },
                thumbnail: { await model.app.clipboardThumbnail($0) }
            ) { groups, doc, source in model.app.pasteInto(groups, doc: doc, from: source) }
        }
        .loadStage(model.waiting, $model.openStage)
        // The crop frame takes the focus when it shows; the photo takes it back.
        .onChange(of: model.cropping) { _, on in if !on { focus = .photo } }
        .onChange(of: [model.retouching, model.masking]) { if !model.cropping { focus = .photo } }
        // Space presses the buttons of a tool's panel; anywhere else it is the hand tool (`CanvasScroll`).
        .onChange(of: (model.cropping || model.toolOpen) && focus == .rightPanel, initial: true) { _, on in
            model.toolPanelFocused = on
        }
        // This runs before the focused view's own keys: Return in a tool's panel is that panel's.
        .onKeyPress(keys: [.return, .escape]) { press in
            guard model.cropping || model.toolOpen, press.key == .escape || focus != .rightPanel else { return .ignored }
            return model.app.key(press, focus: .other)
        }
        // ⌃1 to ⌃5 work wherever the focus is, except in a text field.
        .onKeyPress(keys: ["1", "2", "3", "4", "5"], phases: .down) { press in
            press.modifiers.contains(.control) ? model.app.key(press, focus: .other) : .ignored
        }
    }

    /// The controls of Crop, Retouch or Masks while it is on, else the panel.
    @ViewBuilder private var rightPanel: some View {
        if model.cropping {
            toolPanel { CropPanel(model: model, tokens: tokens) }
        } else if model.retouching {
            toolPanel { RetouchPanel(model: model, tokens: tokens) }
        } else if model.masking {
            toolPanel { MaskPanel(model: model, extras: model.app.extras, tokens: tokens) }
        } else {
            PanelView(model: model, tokens: tokens, focus: $focus, tab: tab)
        }
    }

    /// The binding covers all that is inside: Tab lands on the first control, and it stays set on any other.
    private func toolPanel(@ViewBuilder _ panel: () -> some View) -> some View {
        panel()
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .focused($focus, equals: .rightPanel)
            .onKeyPress(keys: [.tab, Self.backTab]) { tab($0, from: .rightPanel) }
            // 1 to 7 open a tool, as in the other panels.
            .onKeyPress(characters: .decimalDigits) { press in
                guard !model.fieldEditing, !(NSApp.keyWindow?.firstResponder is NSText),
                    case .tab(let i)? = PanelKey(KeyCombo(press))
                else { return .ignored }
                model.openTool(EditTool.allCases[i])
                return .handled
            }
    }

    /// Tab or ⇧Tab in a region: the next stop of `UIPolicy.focusOrder` that can take focus now. Each region is one stop;
    /// what is inside takes the arrows. AppKit's key-view loop still walks the inside of the
    /// right panel with Full Keyboard Access (`PanelView.key`).
    private func tab(_ press: KeyPress, from stop: FocusStop) -> KeyPress.Result {
        let backward = press.modifiers.contains(.shift) || press.key == Self.backTab
        guard
            let next = UIPolicy.nextStop(
                from: stop, backward: backward, present: present,
                fullKeyboardAccess: NSApp.isFullKeyboardAccessEnabled)
        else { return .ignored }
        focus = next
        return .handled
    }

    /// AppKit's ⇧Tab character (`NSBackTabCharacter`).
    nonisolated static let backTab = KeyEquivalent("\u{19}")

    // A shape, not a bare Color: a Color overlay spreads into the safe area and ran up through the toolbar.
    private var divider: some View { Divider().overlay(Rectangle().fill(tokens(.line))) }

    /// "Crop (R)": the label and the action's first key from `keys.json`, when it has one.
    static func tip(_ label: String, _ action: String?, _ router: KeyRouter?) -> String {
        guard let action, let key = router?.menuItems.first(where: { $0.action == action })?.shown.first else {
            return label
        }
        if action == "view.before_hold" { return "\(label) (hold \(key))" }
        return "\(label) (\(KeyMenuItem.symbols(key)))"
    }

}
