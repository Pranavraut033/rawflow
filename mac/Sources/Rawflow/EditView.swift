// SPDX-License-Identifier: GPL-3.0-or-later
// The compact Edit view (design/wireframes/v2-edit-compact.html, approved for SwiftUI): tool rail, canvas, right
// panel and filmstrip. The toolbar, footer and start-up states are the shell's (`Shell.swift`). Text from data uses
// `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.TripStatusReq
import SwiftUI

struct EditView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let policy: UIPolicy
    @FocusState private var focus: FocusStop?
    /// The rail button the keyboard is on, by its label.
    @FocusState private var railAt: String?

    /// The stops this view has now (S10 §2.7.3): no presets panel yet; the top bar is the window toolbar. The
    /// action bar is disabled and the panel empty with no photo open.
    private var present: Set<FocusStop> {
        // ponytail: the step bar is not a stop yet: S14 §2.13 item 4 does not name it.
        // ponytail: help line is not a stop until the accessibility pass (owner, 2026-12-13).
        var stops: Set<FocusStop> = [.toolStrip, .photo, .filmstrip]
        if model.current != nil {
            if !model.versionsOff { stops.insert(.versions) }
            if !model.cropping { stops.insert(.actionBar) }  // not drawn under the crop frame
            if model.cropping || model.toolOpen || model.panel != nil { stops.insert(.rightPanel) }
        }
        return stops
    }

    var body: some View {
        // Regions are declared in `UIPolicy.focusOrder`, each a focus section; Tab moves between them by that order
        // (`tab`), and arrows move inside one.
        VStack(spacing: 0) {
            // Always there, so the photo under it never moves.
            TripBar(
                app: model.app, trip: model.currentFolderId.map { TripStatusReq(folder: $0, trip: nil) }, tokens: tokens
            )
            .background(Backdrop(region: .header, policy: policy, tokens: tokens))
            divider
            HStack(spacing: 0) {
                rail.frame(width: 44).background(Backdrop(region: .toolRail, policy: policy, tokens: tokens))
                    .onKeyPress(keys: [.tab, Self.backTab]) { tab($0, from: .toolStrip) }
                    .focusSection()
                divider
                VStack(spacing: 0) {
                    VersionStrip(model: model, tokens: tokens, focus: $focus, tab: tab)
                        .background(Backdrop(region: .toolbar, policy: policy, tokens: tokens))
                        .focusSection()
                    divider
                    CanvasView(model: model, tokens: tokens, policy: policy, focus: $focus, tab: tab)
                        .focusSection()
                }
                divider
                rightPanel
                    .frame(width: PanelView.width)
                    .background(Backdrop(region: .rightPanel, policy: policy, tokens: tokens))
                    .focusSection()
            }
            divider
            FilmstripView(model: model, tokens: tokens, focus: $focus, tab: tab)
                .frame(height: 84)
                .background(Backdrop(region: .filmstrip, policy: policy, tokens: tokens))
                .focusSection()
        }
        .sheet(isPresented: Binding(get: { model.app.pasting }, set: { model.app.pasting = $0 })) {
            PasteSheet(
                initial: model.app.pasteGroups, tokens: tokens,
                action: model.app.pasteMode == .apply ? "Apply to \(AppModel.photos(model.app.editTargets.count))" : "Paste",
                history: model.app.pasteMode == .paste ? model.app.clipboard : [],
                historyError: model.app.clipboardError,
                onTogglePin: { model.app.toggleClipboardPin(at: $0) },
                onRemove: { model.app.removeClipboardEntry(at: $0) },
                thumbnail: { await model.app.clipboardThumbnail($0) }
            ) { groups, doc in model.app.pasteInto(groups, doc: doc) }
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

    /// The controls of Crop, Retouch or Masks while it is on, else the tabs.
    @ViewBuilder private var rightPanel: some View {
        if model.cropping {
            // The binding covers all that is inside: Tab lands on the first control, and it stays set on any other.
            CropPanel(model: model, tokens: tokens)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .focused($focus, equals: .rightPanel)
                .onKeyPress(keys: [.tab, Self.backTab]) { tab($0, from: .rightPanel) }
        } else if model.retouching {
            RetouchPanel(model: model, tokens: tokens)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .focused($focus, equals: .rightPanel)
                .onKeyPress(keys: [.tab, Self.backTab]) { tab($0, from: .rightPanel) }
        } else if model.masking {
            MaskPanel(model: model, extras: model.app.extras, tokens: tokens)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .focused($focus, equals: .rightPanel)
                .onKeyPress(keys: [.tab, Self.backTab]) { tab($0, from: .rightPanel) }
        } else {
            PanelView(model: model, tokens: tokens, focus: $focus, tab: tab)
        }
    }

    /// Tab or ⇧Tab in a region: the next stop of `UIPolicy.focusOrder` that can take focus now. Each region is one stop;
    /// what is inside takes the arrows. The action bar's buttons keep AppKit's key-view loop, and so does the inside of the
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

    private var rail: some View {
        GlassRail(glass: policy.backdrop(.toolRail) == .glass) {
            ForEach(railItems, id: \.label) { item in
                if item.label == "Focus peek" { Rectangle().fill(tokens(.line)).frame(width: 20, height: 1) }
                railButton(item)
            }
            Spacer()
        }
    }

    private struct RailItem {
        let symbol: String
        let label: String
        var key: String?
        let on: Bool
        var off = false
        var tip = ""
        var action: () -> Void = {}
    }

    private var railItems: [RailItem] {
        [
            // No tool is on; pressed, it ends the one that is.
            RailItem(
                symbol: "slider.horizontal.3", label: "Adjust", on: !(model.cropping || model.toolOpen || model.picking)
            ) { model.adjust() },
            RailItem(
                symbol: "crop.rotate", label: "Crop & rotate", key: "tool.crop", on: model.cropping, off: model.controlsOff
            ) { model.toggleCropping() },
            RailItem(
                symbol: "bandage", label: "Retouch", key: "tool.retouch", on: model.retouching, off: model.controlsOff
            ) { model.toggleRetouching() },
            RailItem(
                symbol: "circle.lefthalf.filled", label: "Masks", key: "tool.masks", on: model.masking, off: model.controlsOff
            ) { model.toggleMasking() },
            RailItem(
                symbol: "eyedropper", label: "White balance picker", key: "tool.wb_picker", on: model.picking,
                off: model.controlsOff
            ) { model.togglePicking() },
            RailItem(symbol: "scope", label: "Focus peek", on: model.focusPeek, off: model.current == nil) {
                model.toggleFocusPeek()
            },
            RailItem(
                symbol: "square.split.2x1", label: "Before and after split", key: "view.split", on: model.split,
                off: model.current == nil || model.toolOpen, tip: " · hold \\ for before"
            ) { model.toggleSplit() },
        ]
    }

    /// The rail is one stop: ↑ and ↓ move along its buttons, Return presses.
    @ViewBuilder private func railButton(_ item: RailItem) -> some View {
        let button = RailButton(
            symbol: item.symbol, on: item.on, glass: policy.backdrop(.toolRail) == .glass, tokens: tokens,
            help: Self.tip(item.label, item.key, model.app.router) + item.tip, action: item.action
        )
        .accessibilityLabel(Text(verbatim: item.label))
        .accessibilityAddTraits(item.on ? .isSelected : [])
        .focusable()
        .focused($railAt, equals: item.label)
        .focusEffectDisabled()
        .overlay { FocusRingShape(on: railAt == item.label, tokens: tokens, cornerRadius: Scale.Radius.medium) }
        .onPanelKey { key in
            switch key {
            case .control(let by):
                let free = railItems.filter { !$0.off }.map(\.label)
                if let at = free.firstIndex(of: item.label), free.indices.contains(at + by) { railAt = free[at + by] }
            case .enter: item.action()
            case .leave where !model.cropping && !model.toolOpen: focus = .photo
            default: return false
            }
            return true
        }
        .disabled(item.off)
        if item.label == "Adjust" { button.focused($focus, equals: .toolStrip) } else { button }
    }

    /// "Crop (R)": the label and the action's first key from `keys.json`, when it has one.
    static func tip(_ label: String, _ action: String?, _ router: KeyRouter?) -> String {
        guard let action, let key = router?.menuItems.first(where: { $0.action == action })?.shown.first else {
            return label
        }
        if action == "view.before_hold" { return "\(label) (hold \(key))" }
        return "\(label) (\(KeyMenuItem.symbols(key)))"
    }

}
