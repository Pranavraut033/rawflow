// SPDX-License-Identifier: GPL-3.0-or-later
// The compact Edit view (design/wireframes/v2-edit-compact.html, approved for SwiftUI): tool rail, canvas, right
// panel and filmstrip. The toolbar, footer and start-up states are the shell's (`Shell.swift`). Text from data uses
// `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import enum RawflowProtocol.Flag
import struct RawflowProtocol.FineTune
import struct RawflowProtocol.FocusMap
import struct RawflowProtocol.Histogram
import struct RawflowProtocol.Item
import struct RawflowProtocol.JobProgress
import struct RawflowProtocol.Meta
import struct RawflowProtocol.Panel
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PanelSection
import struct RawflowProtocol.SectionLayout
import SwiftUI

struct EditView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let policy: UIPolicy
    @FocusState private var focus: FocusStop?

    /// The stops this view has now (S10 §2.7.3): no presets panel yet; the top bar is the window toolbar. The
    /// action bar is disabled and the panel empty with no photo open.
    private var present: Set<FocusStop> {
        // ponytail: help line is not a stop until the accessibility pass (owner, 2026-12-13).
        var stops: Set<FocusStop> = [.toolStrip, .photo, .filmstrip]
        if model.current != nil {
            stops.insert(.actionBar)
            if model.panel != nil { stops.insert(.rightPanel) }
        }
        return stops
    }

    var body: some View {
        // Regions are declared in `UIPolicy.focusOrder`, each a focus section; Tab on the custom stops (photo,
        // filmstrip, help line) moves by that order (`tab`), and native controls follow it from their region.
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                rail.frame(width: 44).background(Backdrop(region: .toolRail, policy: policy, tokens: tokens))
                    .focusSection()
                divider
                CanvasView(model: model, tokens: tokens, policy: policy, focus: $focus, tab: tab)
                    .focusSection()
                divider
                PanelView(model: model, tokens: tokens, focus: $focus)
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
                onRemove: { model.app.removeClipboardEntry(at: $0) }
            ) { groups, doc in model.app.pasteInto(groups, doc: doc) }
        }
        .loadStage(model.opening, $model.openStage)
        .onKeyPress(keys: [.return, .escape]) { press in
            guard model.cropping else { return .ignored }
            return model.app.key(press, focus: .other)
        }
    }

    /// Tab or ⇧Tab on a custom stop: the next stop of `UIPolicy.focusOrder` that can take focus now.
    /// ponytail: only the custom stops (photo, filmstrip, help line) take Tab here. Inside the rail, the action bar and
    /// the right panel, and when leaving them, Tab is AppKit's key-view loop, so S14-A38 checks that order by hand.
    /// The filmstrip's handler also catches Tab from a focused tile, so the filmstrip is one stop; tiles take ← →.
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
    static let backTab = KeyEquivalent("\u{19}")

    // A shape, not a bare Color: a Color overlay spreads into the safe area and ran up through the toolbar.
    private var divider: some View { Divider().overlay(Rectangle().fill(tokens(.line))) }

    private var rail: some View {
        GlassRail(glass: policy.backdrop(.toolRail) == .glass) {
            railButton("slider.horizontal.3", "Adjust", on: true) {}.focused($focus, equals: .toolStrip)
            railButton("crop.rotate", "Crop & rotate", key: "tool.crop", on: model.cropping) { model.toggleCropping() }
                .disabled(model.controlsOff)
            railButton("eyedropper", "White balance picker", key: "tool.wb_picker", on: model.picking) {
                policy.easeIfClicked(.standard) { model.togglePicking() }
            }
                .disabled(model.controlsOff)
            Rectangle().fill(tokens(.line)).frame(width: 20, height: 1)
            railButton("scope", "Focus peek", on: model.focusPeek) { model.toggleFocusPeek() }
                .disabled(model.current == nil)
            railButton(
                "square.split.2x1", "Before and after split", key: "view.split", on: model.split,
                help: EditView.tip("Before and after split", "view.split", model.app.router) + " · hold \\ for before"
            ) { model.toggleSplit() }
                .disabled(model.current == nil)
            Spacer()
        }
    }

    private func railButton(
        _ symbol: String, _ label: String, key: String? = nil, on: Bool, help: String? = nil,
        _ action: @escaping () -> Void
    ) -> some View {
        RailButton(
            symbol: symbol, on: on, glass: policy.backdrop(.toolRail) == .glass, tokens: tokens,
            help: help ?? Self.tip(label, key, model.app.router), action: action
        )
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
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

/// The rail's two flip buttons: their own view, so the document read stays out of the Edit view's body.
struct FlipButtons: View {
    let model: EditModel
    let tokens: Tokens
    let glass: Bool

    var body: some View {
        flip("arrow.left.and.right.righttriangle.left.righttriangle.right", "Flip horizontal", "geometry.flip_h", true)
        flip("arrow.up.and.down.righttriangle.up.righttriangle.down", "Flip vertical", "geometry.flip_v", false)
    }

    private func flip(_ symbol: String, _ label: String, _ path: String, _ horizontal: Bool) -> some View {
        let on = model.flipped(path)
        return RailButton(symbol: symbol, on: on, glass: glass, tokens: tokens, help: label) {
            model.flip(horizontal: horizontal)
        }
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
        .disabled(model.controlsOff)
    }
}

extension UIPolicy {
    /// A change that a click and a key can both start: the click eases it, the key makes it at once.
    @MainActor func easeIfClicked(_ motion: Motion, _ change: () -> Void) {
        if startedByPointer { withMotion(motion, change) } else { change() }
    }
}

extension View {
    /// One fold of the right panel: the inset every row shares, and a line under it.
    func panelFold(_ tokens: Tokens) -> some View {
        padding(.horizontal, PanelView.rowPadding)
            .padding(.vertical, Scale.Space.xs)
            .overlay(alignment: .bottom) { Rectangle().fill(tokens(.line)).frame(height: 1) }
    }
}

/// The photo on the solid `photo-surround` token: no shadow, gradient, material or glass on or around it (S14 §2.13
/// item 2). Base thumbnail first, then each frame as it comes, never animated. In split mode the before
/// frame fills the photo left of a solid divider.
struct CanvasView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let policy: UIPolicy
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @Environment(\.displayScale) private var scale
    @State private var scroll = CanvasScroll()
    /// The pinch's last scale, so each change zooms by the step since the one before.
    @State private var pinched = 1.0
    @State private var hoveringCanvas = false
    @State private var barVisible = true
    @State private var fadeTask: Task<Void, Never>?
    @State private var panning = false
    @State private var panLast: CGSize = .zero
    @State private var handCursor: HandCursor = .none

    private enum HandCursor { case none, open, closed }

    /// The pointer eases the bar in; a key shows it at once.
    private func wakeActionBar(byPointer: Bool) {
        fadeTask?.cancel()
        fadeTask = nil
        if byPointer { policy.withMotion(.standard) { barVisible = true } } else { barVisible = true }
        if !hoveringCanvas { scheduleActionBarFade() }
    }

    private func scheduleActionBarFade() {
        fadeTask?.cancel()
        fadeTask = Task {
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            policy.withMotion(.exit) { barVisible = false }
        }
    }

    private var desiredHandCursor: HandCursor {
        guard hoveringCanvas else { return .none }
        if model.spaceHeld { return panning ? .closed : .open }
        if model.isZoomedIn && !model.cropping && !model.picking {
            return panning ? .closed : .open
        }
        return .none
    }

    private func syncCursor() {
        let want = desiredHandCursor
        guard want != handCursor else { return }
        if handCursor != .none { NSCursor.pop() }
        switch want {
        case .open: NSCursor.openHand.push()
        case .closed: NSCursor.closedHand.push()
        case .none: break
        }
        handCursor = want
    }

    var body: some View {
        ZStack {
            Rectangle().fill(tokens(.photoSurround))
            if model.cropping {
                VStack(spacing: 0) {
                    CropTopStrip(model: model, tokens: tokens, policy: policy)
                        .padding(.horizontal, Scale.Space.m)
                        .padding(.top, Scale.Space.m)
                        .padding(.bottom, Scale.Space.s)
                    HStack(spacing: Scale.Space.s) {
                        GeometryReader { geo in
                            photo(geo.size)
                                .onChange(of: geo.size, initial: true) { _, size in
                                    model.setViewport(size, scale: scale)
                                }
                        }
                        TransformSlidersPanel(model: model, tokens: tokens)
                            .frame(width: 204)
                    }
                    .padding(.horizontal, Scale.Space.m)
                    VStack(spacing: Scale.Space.s) {
                        StraightenDial(model: model, tokens: tokens)
                            .frame(maxWidth: 460)
                        CropBottomButtons(model: model, tokens: tokens)
                    }
                    .frame(minHeight: 64)
                    .padding(.horizontal, Scale.Space.m)
                    .padding(.top, Scale.Space.s)
                    .padding(.bottom, Scale.Space.m)
                }
            } else {
                GeometryReader { geo in
                    ZStack {
                        photo(geo.size)
                        VStack(spacing: Scale.Space.s) {
                            Spacer()
                            BatchLine(app: model.app, tokens: tokens)
                            actionBar
                                .opacity(barVisible ? 1 : 0)
                                .allowsHitTesting(barVisible)
                        }
                        .padding(Scale.Space.m)
                    }
                    .onChange(of: geo.size, initial: true) { _, size in model.setViewport(size, scale: scale) }
                }
            }
        }
        .onHover { inside in
            hoveringCanvas = inside
            if inside { wakeActionBar(byPointer: true) } else { scheduleActionBarFade() }
        }
        .onAppear { scroll.start(model) }
        .onDisappear {
            scroll.stop()
            fadeTask?.cancel()
            fadeTask = nil
            if handCursor != .none {
                NSCursor.pop()
                handCursor = .none
            }
        }
        .onChange(of: model.barPoke) { _, _ in wakeActionBar(byPointer: false) }
        .onChange(of: model.spaceHeld) { _, _ in syncCursor() }
        .onChange(of: panning) { _, _ in syncCursor() }
        .onChange(of: hoveringCanvas) { _, _ in syncCursor() }
        .onChange(of: model.isZoomedIn) { _, _ in syncCursor() }
        .onChange(of: model.cropping) { _, _ in syncCursor() }
        .onChange(of: model.picking) { _, _ in syncCursor() }
    }

    /// The photo stop: the surround, the photo (or the split), the spinner; the canvas keys go here.
    private func photo(_ size: CGSize) -> some View {
        let move = model.standIn  // until the frame for the asked view arrives
        return ZStack {
            Rectangle().fill(tokens(.photoSurround))
            Group {
                if let frame = model.frame {
                    ZStack {
                        if model.splitShown, let before = model.beforeFrame {
                            SplitPhoto(
                                after: frame, before: before, split: $model.splitGeometry, container: size,
                                tokens: tokens)
                        } else {
                            Image(decorative: frame, scale: 1).resizable().scaledToFit()
                        }
                        // A card's preview is rendered kept, so it does not fit the whole turned picture.
                        if let hover = model.hoverFrame, model.shownCrop == nil, !model.splitShown {
                            Image(decorative: hover, scale: 1).resizable().scaledToFit()
                        }
                        if model.focusPeek, !model.cropping, let focusMap = model.focusMap {
                            FocusOverlay(
                                map: focusMap,
                                photoRect: SplitGeometry.fit(CGSize(width: frame.width, height: frame.height), in: size),
                                containerSize: size
                            )
                        }
                    }
                    .scaleEffect(move?.scale ?? 1)
                    .offset(x: move?.dx ?? 0, y: move?.dy ?? 0)
                } else if let thumb = model.baseThumb {
                    Image(nsImage: thumb).resizable().scaledToFit()
                }
            }
            .transaction { $0.animation = nil }  // the photo never animates, whatever else changes with it
            if model.frame == nil {
                if model.baseThumb == nil {
                    noPicture
                } else if model.openStage == .spinner {
                    HStack(spacing: Scale.Space.s) {
                        ProgressView().controlSize(.small)
                        Text(verbatim: loadingLabel).font(.scale(.label)).foregroundStyle(tokens(.text))
                    }
                    .padding(Scale.Space.s)
                    .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
                    .transition(policy.fade)
                }
            }
            // The frame shows the whole turned picture (`shownCrop` is set with it): the kept frame and the fade sit on it.
            if model.cropping, let frame = model.frame, let space = model.shownCrop {
                CropLayer(
                    model: model, space: space,
                    size: SplitGeometry.fit(CGSize(width: frame.width, height: frame.height), in: size).size,
                    tokens: tokens)
            }
            if model.picking, let frame = model.frame {
                let rect = SplitGeometry.fit(CGSize(width: frame.width, height: frame.height), in: size)
                PickOverlay(size: rect.size) { model.pickWhite($0.x, $0.y) }
                HintChip("Click a grey area, or press Enter for the centre", symbol: "eyedropper", tokens)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                    .padding(Scale.Space.s)
                    .allowsHitTesting(false)
                    .transition(policy.fade)
            }
            if model.spaceHeld || (model.isZoomedIn && !model.cropping && !model.picking) {
                Color.clear
                    .contentShape(.rect)
                    .gesture(
                        DragGesture(minimumDistance: 1)
                            .onChanged { drag in
                                panning = true
                                let dx = -(drag.translation.width - panLast.width)
                                let dy = -(drag.translation.height - panLast.height)
                                panLast = drag.translation
                                model.panBy(dx: dx, dy: dy, force: model.spaceHeld)
                            }
                            .onEnded { _ in
                                panning = false
                                panLast = .zero
                            }
                    )
            }
        }
        .clipped()  // the stand-in may reach past the canvas
        .onContinuousHover { phase in
            if case .active(let p) = phase {
                scroll.pointer = CGPoint(x: p.x - size.width / 2, y: p.y - size.height / 2)
                model.loupeMove(scroll.pointer)
            } else {
                scroll.pointer = nil
            }
        }
        // Pinch zooms about where it started; ⌘-scroll and scroll are `CanvasScroll`'s.
        .gesture(
            MagnifyGesture()
                .onChanged { pinch in
                    model.zoomAt(
                        factor: pinch.magnification / pinched, px: pinch.startLocation.x - size.width / 2,
                        py: pinch.startLocation.y - size.height / 2)
                    pinched = pinch.magnification
                }
                .onEnded { _ in pinched = 1 }
        )
        .focusable()
        .focused(focus, equals: .photo)
        .focusEffectDisabled() // ponytail: no region ring until the accessibility pass
        .onChange(of: model.picking) { _, on in if on { focus.wrappedValue = .photo } }
        .onKeyPress(keys: [.tab, EditView.backTab]) { tab($0, .photo) }
        // Enter picks the centre and Esc cancels while the white balance picker is on; otherwise route through KeyRouter.
        .onKeyPress(keys: [.return, .escape]) { press in
            if model.picking {
                if press.key == .escape { model.picking = false } else { model.pickWhite(0.5, 0.5) }
                return .handled
            }
            return model.app.key(press, focus: .canvas)
        }
        .onKeyPress { model.app.key($0, focus: .canvas) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: photoLabel))
    }

    private var loadingLabel: String { model.reading ? "Reading this photo…" : "Loading this photo…" }

    /// The canvas without a picture: none open, one that did not open, or one still loading that has no thumbnail.
    @ViewBuilder private var noPicture: some View {
        let library = KitAction("Open Library") { model.app.go(.library) }
        if let item = model.current {
            if let failure = model.openFailure {
                StateMessage(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "This photo did not open", message: failure,
                    action: KitAction("Try again") { Task { await model.open(item) } })
            } else {
                Color.clear
                    .loading(model.opening, label: loadingLabel) {
                        Skeleton(tokens: tokens).aspectRatio(3 / 2, contentMode: .fit)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    .padding(Scale.Space.xl)
            }
        } else if model.items.isEmpty && model.itemsError == nil {
            StateMessage(
                tokens: tokens, icon: "photo.on.rectangle", iconToken: .muted, title: "No photos yet",
                message: "Add a folder in the Library view.", action: library)
        } else {
            StateMessage(
                tokens: tokens, icon: "photo", iconToken: .muted, title: "No photo open", message: EditModel.chooseText,
                action: library)
        }
    }

    private var photoLabel: String {
        guard let item = model.current else { return "No photo open" }
        return [
            item.name, model.offline ? "offline" : nil, model.showBefore ? "before" : nil,
            model.split ? "before and after split" : nil, item.edited ? "edited" : nil,
        ]
        .compactMap { $0 }.joined(separator: ", ")
    }

    /// The floating action bar: a Liquid Glass capsule over the photo (owner, 2026-12-13; S14 §2.13 item 2).
    private var actionBar: some View {
        HStack(spacing: Scale.Space.xs / 2) {
            flagChip
            barDivider
            barButton("Undo", "arrow.uturn.backward", key: "edit.undo") { model.undo() }.focused(focus, equals: .actionBar)
            barButton("Redo", "arrow.uturn.forward", key: "edit.redo") { model.redo() }
            barText(Text("Reset")) { model.resetAll() }
                .disabled(!model.canReset)
                .accessibilityLabel(Text(verbatim: "Reset to original"))
                .help(Text(verbatim: EditView.tip("Reset to original", "edit.reset_all", model.app.router) + " · Undo brings the edit back"))
            barDivider
            // Off only once the loading shows: these flicker on every photo otherwise. The model refuses them meanwhile.
            barButton("Zoom out", "minus.magnifyingglass", key: "view.zoom_out") { model.zoomOut() }
                .disabled(zoomOff || (model.canZoom && !model.canZoomOut))
            barText(Text(verbatim: model.zoomLabel).monospacedDigit(), minWidth: 44) { model.zoomToggle() }
                .accessibilityLabel(Text(verbatim: "Zoom: \(model.zoomLabel)"))
                .help(Text(verbatim: "Fit ↔ 100 % (Z) · ⌘-scroll or pinch to zoom, drag or scroll to pan"))
                .disabled(zoomOff)
            barButton("Zoom in", "plus.magnifyingglass", key: "view.zoom_in") { model.zoomIn() }
                .disabled(zoomOff)
            // No Before button: the rail's split shows before and after (owner 2026-12-14); `\` still holds Before.
            barDivider
            barButton("Copy edits", "doc.on.doc", key: "edit.copy") { model.copyEdits() }.disabled(model.hash == nil)
            barButton(
                "Paste edits…", "doc.on.clipboard", key: "edit.paste_picker",
                help: EditView.tip("Paste edits…", "edit.paste_picker", model.app.router) + " · ⌘V pastes last groups"
            ) { model.app.paste() }
                .disabled(model.controlsOff || model.app.batchRunning)
            let n = model.app.editTargets.count
            if n > 1 {
                let off = model.controlsOff || model.app.batchRunning
                Group {
                    barText(Text(verbatim: "Apply to \(n) selected")) { model.app.applyPicker() }
                        .help(Text(verbatim: "Apply current edits to \(n) selected photos"))
                    barText(Text(verbatim: "Auto on \(n) selected")) { model.app.autoEdit() }
                        .help(Text(verbatim: "Auto look on \(n) selected photos (A)"))
                }
                .numberRoll(n)
                .disabled(off)
                .transition(policy.fade)
            }
        }
        .padding(.horizontal, Scale.Space.s)
        .padding(.vertical, Scale.Space.xs)
        .glassBar(policy.backdrop(.actionBar), tokens: tokens)
        // Keeps the glass readable over a bright photo.
        .background(tokens(.surface).opacity(0.6), in: .capsule)
        .disabled(model.current == nil)
    }

    private var zoomOff: Bool { model.controlsOff || model.cropping || model.picking }

    private var barDivider: some View { Divider().frame(height: Scale.Space.l) }

    private var flagChip: some View {
        let current = model.currentFlag
        let (symbol, text, tint): (String, String, Color) =
            switch current {
            case .pick: ("checkmark.circle.fill", "Kept", tokens(.success))
            case .reject: ("xmark.circle.fill", "Rejected", tokens(.danger))
            case .none: ("flag", "Flag", tokens(.muted))
            }
        return Menu {
            Button("Pick (P)") { if let open = model.current { model.app.flag(.pick, targets: [open]) } }
            Button("Reject (X)") { if let open = model.current { model.app.flag(.reject, targets: [open]) } }
            Button("Unflag (U)") { if let open = model.current { model.app.flag(.none, targets: [open]) } }
        } label: {
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: symbol).foregroundStyle(tint)
                Text(verbatim: text).font(.scale(.label))
            }
            .padding(.horizontal, Scale.Space.s)
            .frame(minHeight: UIPolicy.minimumTarget)
            .contentShape(.rect)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .hoverRow(tokens)
        .pointerStyle(.link)
        .accessibilityLabel(Text(verbatim: "Flag: \(text)"))
        .help(Text(verbatim: "Flag: Pick (P) · Reject (X) · Unflag (U)"))
    }

    private func barButton(
        _ label: String, _ symbol: String, key: String? = nil, help: String? = nil, _ action: @escaping () -> Void
    ) -> some View {
        Button(label, systemImage: symbol, action: action)
            .kitButton(.icon(), tokens)
            .help(Text(verbatim: help ?? EditView.tip(label, key, model.app.router)))
    }

    private func barText(_ text: Text, minWidth: CGFloat? = nil, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            text.font(.scale(.label)).foregroundStyle(tokens(.text))
                .padding(.horizontal, Scale.Space.s)
                .frame(minWidth: minWidth, minHeight: UIPolicy.minimumTarget)
                .contentShape(.rect)
        }
        .ringButton(tokens, cornerRadius: Scale.Radius.medium)
    }
}

/// Scroll over the canvas: ⌘-scroll zooms about the pointer, plain scroll pans (Figma style, as Tauri's `Canvas.tsx`).
/// ponytail: SwiftUI has no scroll-wheel event with deltas and modifier keys, so an `NSEvent` local monitor reads
/// them; the canvas only tells it where the pointer is.
@MainActor
final class CanvasScroll {
    /// The pointer in points from the canvas centre; nil outside the canvas.
    var pointer: CGPoint?
    private var monitor: Any?
    /// The `\` hold ends at key up, or when the app loses focus (Tauri `Edit.tsx` listens for keyup and blur).
    private var keyUp: Any?
    private var holdCode: UInt16?
    private var spaceCode: UInt16?
    private var resign: NSObjectProtocol?
    private weak var held: EditModel?

    func start(_ model: EditModel) {
        guard monitor == nil else { return }
        held = model
        // The hold ends at the key up of the same physical key that went down (a layout's characters can change).
        keyUp = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { [weak self, weak model] event in
            let (down, code, text, mods) = (event.type == .keyDown, event.keyCode, event.characters, event.modifierFlags)
            let consumed = MainActor.assumeIsolated {
                guard let self, let model else { return false }
                if down {
                    if text == "\\" { self.holdCode = code }
                    let typing = model.fieldEditing || NSApp.keyWindow?.firstResponder is NSText
                    let modal = NSApp.keyWindow?.sheetParent != nil || NSApp.modalWindow != nil
                    let bareSpace = code == 49 && mods.intersection([.command, .control, .option]).isEmpty
                    if bareSpace && model.app.view == .edit && !typing && !modal {
                        self.spaceCode = code
                        model.spaceHeld = true
                        return true
                    }
                } else {
                    if code == self.holdCode {
                        self.holdCode = nil
                        model.holdBefore(false)
                    }
                    if code == self.spaceCode {
                        self.spaceCode = nil
                        model.spaceHeld = false
                        return true
                    }
                }
                return false
            }
            return consumed ? nil : event
        }
        resign = NotificationCenter.default.addObserver(
            forName: NSApplication.didResignActiveNotification, object: nil, queue: .main
        ) { [weak self, weak model] _ in
            MainActor.assumeIsolated {
                self?.spaceCode = nil
                model?.holdBefore(false)
                model?.spaceHeld = false
            }
        }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self, weak model] event in
            // Local monitors run on the main thread; only a Bool crosses back, as `NSEvent` is not Sendable.
            let (dx, dy, command, shift, precise) = (
                event.scrollingDeltaX, event.scrollingDeltaY, event.modifierFlags.contains(.command),
                event.modifierFlags.contains(.shift), event.hasPreciseScrollingDeltas
            )
            let used = MainActor.assumeIsolated {
                guard let self, let model, let at = self.pointer, model.canZoom else { return false }
                let k = precise ? 1.0 : 10.0  // a wheel's lines are not trackpad points
                if command {
                    model.zoomAt(factor: min(2, max(0.5, exp(dy * 0.01))), px: at.x, py: at.y)
                } else if shift && dx == 0 {
                    model.panBy(dx: -dy * k, dy: 0)
                } else {
                    model.panBy(dx: -dx * k, dy: -dy * k)
                }
                return true
            }
            return used ? nil : event
        }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        if let keyUp { NSEvent.removeMonitor(keyUp) }
        keyUp = nil
        if let resign { NotificationCenter.default.removeObserver(resign) }
        resign = nil
        spaceCode = nil
        held?.holdBefore(false)
        held?.spaceHeld = false
    }
}

/// Semi-transparent red tint over the sharp grid cells (`score >= 2.0`) of the displayed photo.
struct FocusOverlay: View {
    let map: FocusMap
    let photoRect: CGRect
    let containerSize: CGSize
    private static let tint = Color(.sRGB, red: 1, green: 0.1, blue: 0.1).opacity(0.35)

    var body: some View {
        Canvas { ctx, _ in
            for rect in FocusMapLayout.sharpRects(in: map, photoRect: photoRect) {
                ctx.fill(Path(rect), with: .color(Self.tint))
            }
        }
        .frame(width: containerSize.width, height: containerSize.height)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// A transparent layer over the fitted photo while the white balance picker is on: a crosshair, and a click gives the
/// spot as fractions (u, v) of the photo.
struct PickOverlay: View {
    let size: CGSize
    let pick: (CGPoint) -> Void
    @State private var inside = false

    var body: some View {
        Rectangle().fill(.clear)
            .frame(width: size.width, height: size.height)
            .contentShape(.rect)
            .onHover { hovering in
                // push and pop stay paired: one push per enter, one pop per exit or removal
                if hovering, !inside { NSCursor.crosshair.push() } else if !hovering, inside { NSCursor.pop() }
                inside = hovering
            }
            .onDisappear { if inside { NSCursor.pop() } }
            .onTapGesture { pick(unitPoint($0, in: CGRect(origin: .zero, size: size))) }
            .accessibilityHidden(true)
    }
}

/// The split: the after frame, the before frame left of the divider, and the divider, all drawn into the photo's
/// fitted rect so frames of different sizes line up. The divider and its handle are solid tokens, never glass
/// (S14 §2.13 item 2). Drag the handle, or adjust it with VoiceOver, to move it.
struct SplitPhoto: View {
    let after: CGImage
    let before: CGImage
    @Binding var split: SplitGeometry
    let container: CGSize
    let tokens: Tokens

    var body: some View {
        let rect = SplitGeometry.fit(CGSize(width: after.width, height: after.height), in: container)
        let x = split.dividerX(photo: rect)
        ZStack(alignment: .topLeading) {
            Canvas { ctx, _ in
                ctx.draw(Image(decorative: after, scale: 1), in: rect)
                var left = ctx
                left.clip(to: Path(split.beforeRect(photo: rect)))
                left.draw(Image(decorative: before, scale: 1), in: rect)
                ctx.fill(
                    Path(CGRect(x: x - 1, y: rect.minY, width: 2, height: rect.height)), with: .color(tokens(.text)))
            }
            .accessibilityHidden(true)
            if rect.width > 160 {
                HStack {
                    HintChip("Before", tokens)
                    Spacer()
                    HintChip("After", tokens)
                }
                .padding(Scale.Space.s)
                .frame(width: rect.width, height: rect.height, alignment: .top)
                .offset(x: rect.minX, y: rect.minY)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            }
            handle(height: rect.height)
                .position(x: x, y: rect.midY)
                .gesture(
                    DragGesture(minimumDistance: 0, coordinateSpace: .named("split"))
                        .onChanged { split.drag(toX: $0.location.x, photo: rect) })
        }
        .frame(width: container.width, height: container.height)
        .coordinateSpace(.named("split"))
    }

    /// A 26 × 26 point grip on the divider; the whole 28 pt strip along the divider takes the drag.
    /// ponytail: the divider has no key of its own (the photo's arrows are photo.prev and photo.next); it moves by
    /// drag and by VoiceOver adjust.
    private func handle(height: CGFloat) -> some View {
        ZStack {
            Rectangle().fill(.clear).frame(width: 28, height: height).contentShape(.rect)
            Circle()
                .fill(tokens(.surface))
                .overlay { Circle().strokeBorder(tokens(.text), lineWidth: 1) }
                .overlay {
                    Image(systemName: "arrow.left.and.right").font(.scale(.caption)).fontWeight(.semibold)
                        .foregroundStyle(tokens(.text))
                }
                .frame(width: 26, height: 26)
        }
        .frame(width: 28, height: max(26, height))
        .pointerStyle(.columnResize)
        .accessibilityElement()
        .accessibilityLabel("Before and after divider")
        .accessibilityValue(Text(verbatim: "\(Int((split.fraction * 100).rounded())) percent before"))
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: split.move(1)
            case .decrement: split.move(-1)
            @unknown default: break
            }
        }
    }
}

/// The Look's Strength slider, off while no preset is set; its own view, so the document read stays out of `PanelView`.
struct StrengthRow: View {
    let model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        SliderRow(model: model, control: control, tokens: tokens, value: model.value(control), percent: true)
            .equatable()
            .disabled(DocPath.get(model.doc, "preset") == nil)
    }
}

struct PanelView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    /// The Edit view's focus: the Look | Fine-tune control is the right panel's entry stop.
    let focus: FocusState<FocusStop?>.Binding

    /// The rows' text size: the wireframe's 12 px body (design/wireframes/v2-edit-compact.html).
    static let fontSize = Scale.Text.label.rawValue
    static let valueWidth: CGFloat = 46
    static let rowPadding = Scale.Space.m
    /// Tauri's 288 px column (`Edit.tsx`), with its 78 px label column; a long label is cut and shown on hover.
    static let width: CGFloat = 288
    static let labelWidth: CGFloat = 78
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // Not off with the controls: the tab can be switched while a photo loads. It is the panel's entry stop.
            Ringed(tokens: tokens, entry: focus) {
                PanelTabBar(selection: $model.panelTab, tokens: tokens)
            }
            .padding(.horizontal, Self.rowPadding)
            .padding(.vertical, Scale.Space.xs)
            if let off = model.offReason { offLine(off) }
            ScrollViewReader { scroller in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        if model.current == nil && model.panelTab != .look {
                            StateCard(
                                tokens: tokens, icon: "photo", title: "No photo open",
                                message: model.panelTab == .details
                                    ? "Choose a photo to see its details." : "Choose a photo to adjust it.")
                        } else {
                            if model.panelTab != .details {
                                if model.current != nil { CloseUpsFold(model: model, tokens: tokens) }
                                PhotoNotesFold(model: model, tokens: tokens)
                            }
                            switch model.panelTab {
                            case .look: LookPanel(model: model, tokens: tokens)
                            case .fineTune: fineTune
                            case .details: DetailsPanel(model: model, tokens: tokens)
                            }
                        }
                    }
                }
                .task(id: model.reveal) {  // "Go to": the sections open first (`SectionView`), then the row is brought in
                    guard let id = model.reveal else { return }
                    try? await Task.sleep(for: .milliseconds(150))
                    policy.withMotion(.move) { scroller.scrollTo(id, anchor: .center) }
                    model.reveal = nil
                }
            }
            .clipped()
        }
        .font(.scale(.label))
    }

    /// Why the controls stay off, with the way out when there is one.
    private func offLine(_ reason: String) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            NoticeLine(.warning, reason, tokens).fixedSize(horizontal: false, vertical: true)
            if model.stored == .unreadable, model.canReset {
                Button("Reset this photo") { model.resetAll() }.kitButton(.secondary, tokens)
            }
        }
        .padding(.horizontal, Self.rowPadding)
        .padding(.vertical, Scale.Space.s)
    }

    // MARK: Fine-tune tab: the info lines, histogram, the sections, history

    private var fineTune: some View {
        VStack(alignment: .leading, spacing: 0) {
            PresetInfo(model: model, tokens: tokens)
            HistogramBox(model: model, tokens: tokens)
                .frame(height: 72)
                .padding(.horizontal, Self.rowPadding)
                .padding(.vertical, Scale.Space.s)
            InfoLines(model: model, tokens: tokens)
            sections
                .loading(model.panel == nil, label: "Reading the controls…") {
                    VStack(spacing: Scale.Space.xs) {
                        ForEach(0..<12, id: \.self) { _ in SkeletonRow(tokens: tokens) }
                    }
                    .padding(.horizontal, Self.rowPadding)
                }
                // A photo that opens fast does not grey the panel. Until it is open the rows take no click here, and
                // `PanelControlRow` and `SliderRow` refuse the keys.
                .allowsHitTesting(!model.opening)
                .disabled(model.controlsOff)
            HistoryList(model: model, tokens: tokens)
        }
        .padding(.vertical, Scale.Space.s)
        .motion(model.panelNotice == nil ? .exit : .standard, value: model.panelNotice)
        .motion(.standard, value: model.suggestedControls.isEmpty)
    }

    private var sections: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let panel = model.panel {
                adjustments(panel)
                if let notice = model.panelNotice { noticeRow(notice).transition(policy.fade) }
                let suggested = model.suggestedControls
                if !suggested.isEmpty {
                    SuggestedSectionView(model: model, controls: suggested, tokens: tokens).transition(policy.fade)
                }
                ForEach(panel.sections.filter { SectionView.hasVisibleControls($0) }) { section in
                    SectionView(model: model, section: section, tokens: tokens)
                }
            }
        }
    }

    // MARK: The adaptive panel's header (Tauri `Panel.tsx`): "Adjustments" and the panel menu

    private func adjustments(_ panel: Panel) -> some View {
        HStack {
            Text("Adjustments").font(.scale(.body)).fontWeight(.semibold).accessibilityAddTraits(.isHeader)
            Spacer()
            Menu {
                Toggle(
                    "Learning mode",
                    isOn: Binding(get: { model.learningMode }, set: { model.setLearningMode($0) }))
                Button("Show everything") { model.panelChange(.showEverything) }
                Button("Reset layout") { model.panelChange(.resetLayout) }
                Menu("Customise") {
                    ForEach(panel.sections.filter { SectionView.hasVisibleControls($0) }) { section in
                        Section(section.label) {
                            ForEach(section.controls.filter { !SectionView.isHiddenInPanel($0) }) { control in
                                Toggle(
                                    isOn: Binding(
                                        get: { model.isFront(control.id) },
                                        set: { model.panelChange($0 ? .pin : .unpin, control.id) })
                                ) { Text(verbatim: control.label) }
                            }
                        }
                    }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .frame(width: UIPolicy.minimumTarget, height: UIPolicy.minimumTarget)
                    .contentShape(.rect)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .hoverRow(tokens)
            .pointerStyle(.link)
            .help("Panel menu")
            .accessibilityLabel("Panel menu")
        }
        .padding(.horizontal, Self.rowPadding)
        .padding(.vertical, Scale.Space.xs)
    }

    /// The promotion or bulk-change notice, with Undo and Close (S10-A26, A28).
    private func noticeRow(_ notice: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Scale.Space.xs) {
            NoticeLine(.info, notice, tokens).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            Button("Undo") { model.panelChange(.undo) }.kitButton(.link, tokens)
            Button("Close", systemImage: "xmark") { model.panelNotice = nil }.kitButton(.icon(), tokens).help("Close")
        }
        .padding(.leading, Scale.Space.s)
        .padding(.vertical, Scale.Space.xs)
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)).allowsHitTesting(false) }
        .padding(.horizontal, Self.rowPadding)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.updatesFrequently)
    }
}

/// The preset the values sit over, and its read-only parts (S10 §2.2a info lines). Its own view: it reads the document.
private struct PresetInfo: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        if DocPath.get(model.doc, "preset")?.string != nil {
            Text(verbatim: text)
                .font(.scale(.caption))
                .foregroundStyle(tokens(.muted))
                .lineLimit(4, reservesSpace: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .loading(model.fineMeta == nil && (model.opening || model.fineBusy), label: "Reading the preset…") {
                    SkeletonText(tokens: tokens, lines: 3)
                }
                .padding(.horizontal, PanelView.rowPadding)
                .padding(.vertical, Scale.Space.xs)
        }
    }

    private var text: String {
        guard let meta = model.fineMeta, let preset = meta.preset else { return "" }
        if meta.presetMissing { return "This photo's preset is not installed." }
        let name = model.shelves?.shown.first { $0.id == preset }?.name ?? String(preset.split(separator: "@").first ?? "")
        var lines = [
            "Preset: \(name) at \(Int((meta.strength * 100).rounded()))%",
            "Exposure target, \(String(format: "%+.1f", meta.targetEv)) EV",
            "Auto white balance, \(meta.autoWb.rawValue)",
        ]
        if let lut = meta.lut { lines.append("Colour table, \(Int((lut * 100).rounded()))%") }
        return lines.joined(separator: "\n")
    }
}

/// The history, newest first as the core lists it, folded closed at first (Tauri `History.tsx`).
struct HistoryList: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var open = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Disclosure(title: "History", open: $open, tokens: tokens)
            if open {
                rows
                    .loading(model.opening && model.history.isEmpty, label: "Reading the history…") {
                        SkeletonRow(tokens: tokens)
                    }
                    .transition(policy.fade)
            }
        }
        .panelFold(tokens)
    }

    private var rows: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let error = model.historyError {
                HStack {
                    NoticeLine(.error, error, tokens)
                    Button("Try again") { Task { await model.rereadPhoto() } }.kitButton(.link, tokens)
                }
            } else if model.history.isEmpty {
                Text("No edits yet").foregroundStyle(tokens(.muted)).frame(minHeight: UIPolicy.minimumTarget)
            }
            ForEach(model.history, id: \.entry.seq) { row in
                Button {
                    model.restore(row.entry.seq)
                } label: {
                    HStack(spacing: Scale.Space.s) {
                        Image(systemName: row.entry.isCursor ? "circle.fill" : "circle")
                            .font(.scale(.caption)).imageScale(.small).foregroundStyle(tokens(.muted))
                        Text(verbatim: row.label).lineLimit(1)
                    }
                }
                .kitButton(.row(), tokens)
                .help("Go back to this step")
                .accessibilityLabel(Text(verbatim: row.label + (row.entry.isCursor ? ", current" : "")))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A heading that opens and closes what follows it. A click eases the change, a key makes it at once.
struct Disclosure: View {
    let title: String
    @Binding var open: Bool
    let tokens: Tokens
    /// The quiet look of "More" inside a section.
    var quiet = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        Button {
            policy.easeIfClicked(open ? .exit : .standard) { open.toggle() }
        } label: {
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: "chevron.right")
                    .font(.scale(.caption)).fontWeight(.semibold)
                    .rotationEffect(.degrees(open ? 90 : 0))
                    .frame(width: Scale.Space.m)
                Text(verbatim: title).font(.scale(quiet ? .label : .body)).fontWeight(quiet ? .regular : .semibold)
                Spacer()
            }
            .foregroundStyle(tokens(quiet ? .muted : .text))
            .frame(minHeight: UIPolicy.minimumTarget)
            .contentShape(.rect)
        }
        .ringButton(tokens)
        .accessibilityValue(open ? "expanded" : "collapsed")
    }
}

/// Top-of-Fine-tune "Suggested" group: the 4 controls most used on this trip (or device-wide fallback),
/// reusing the standard panel control rows.
struct SuggestedSectionView: View {
    @Bindable var model: EditModel
    let controls: [PanelControl]
    let tokens: Tokens
    @State private var expanded = true
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Disclosure(title: "Suggested", open: $expanded, tokens: tokens)
            if expanded {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(controls) { control in
                        PanelControlRow(
                            model: model, control: control, tokens: tokens, scrollId: "suggested.\(control.id)")
                    }
                }
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
    }
}

/// One standard control row shared by `SectionView` and `SuggestedSectionView`.
struct PanelControlRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    var scrollId: String? = nil
    @Environment(\.uiPolicy) private var policy

    /// Nothing is written while a photo opens: the document is still the last one's.
    private func write(_ change: () -> Void) { if model.disabled == nil { change() } }

    var body: some View {
        HStack(alignment: .top, spacing: Scale.Space.xs) {
            rowBody.frame(maxWidth: .infinity, alignment: .leading)
            // Learning mode: "?" on top-level rows with fields (not Auto); HSL and split children have none.
            if model.learningMode, !control.fields.isEmpty {
                ExplainButton(model: model, control: control, tokens: tokens).transition(policy.fade)
            }
        }
        .motion(model.learningMode ? .standard : .exit, value: model.learningMode)
        .id(scrollId ?? control.id)
        .contextMenu {
            if !control.fields.isEmpty { Button("Reset") { write { model.reset(control) } } }
            if model.isFront(control.id) {
                Button("Unpin") { model.panelChange(.unpin, control.id) }
            } else {
                Button("Pin") { model.panelChange(.pin, control.id) }
            }
        }
    }

    @ViewBuilder private var rowBody: some View {
        switch control.kind {
        case .slider:
            SliderRow(model: model, control: control, tokens: tokens, value: model.value(control), fine: model.fineRead(control))
                .equatable()
        case .switch(let d):
            let on = model.switchShown(control)
                ?? DocPath.get(model.doc, control.id).flatMap { if case .bool(let b) = $0 { b } else { nil } } ?? d
            let locked = model.switchLocked(control)
            Ringed(tokens: tokens) {
                Toggle(isOn: Binding(get: { on }, set: { next in write { model.setToggle(control, next) } })) {
                    HStack(spacing: Scale.Space.xs) {
                        Text(verbatim: control.label).foregroundStyle(tokens(.muted))
                        if locked { PresetLock(tokens: tokens) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .toggleStyle(.switch)
                .controlSize(.mini)
                .disabled(locked)
            }
            .frame(minHeight: UIPolicy.minimumTarget)
        case .choice(let d, let options):
            let chosen = DocPath.get(model.doc, control.id)?.string ?? d
            Ringed(tokens: tokens) {
                Picker(selection: Binding(get: { chosen }, set: { next in write { model.setChoice(control, next) } })) {
                    ForEach(options, id: \.value) { Text(verbatim: $0.label).tag($0.value) }
                } label: {
                    Text(verbatim: control.label)
                }
            }
        case .hsl(let tabs): HslRow(model: model, control: control, tabs: tabs, tokens: tokens)
        case .splitTone(let controls): SplitToneRow(model: model, control: control, controls: controls, tokens: tokens)
        case .rotate: RotateRow(model: model, control: control, tokens: tokens)
        case .auto: AutoRow(model: model, control: control, tokens: tokens)
        case .wbPicker: WbPickerRow(model: model, control: control, tokens: tokens)
        case .curve: CurveRow(model: model, control: control, tokens: tokens)
        case .crop: CropRow(model: model, control: control, tokens: tokens)
        }
    }
}

/// Marks a control whose value the preset holds; in the row, so the row keeps its height.
private struct PresetLock: View {
    let tokens: Tokens

    var body: some View {
        Image(systemName: "lock.fill").font(.scale(.caption)).foregroundStyle(tokens(.muted))
            .help("From the preset")
            .accessibilityLabel("From the preset")
    }
}

/// One panel section: a header that opens and closes it, its front controls, then "More" in place (S10 §2.2).
/// Rows keep the section's own inset, so "More" rows line up with the front rows and get the same slider width.
struct SectionView: View {
    @Bindable var model: EditModel
    let section: PanelSection
    let tokens: Tokens
    @State private var expanded: Bool
    @Environment(\.uiPolicy) private var policy

    /// Light and Colour start open (Tauri `Panel.tsx` OPEN).
    init(model: EditModel, section: PanelSection, tokens: Tokens) {
        self.model = model
        self.section = section
        self.tokens = tokens
        _expanded = State(initialValue: ["light", "colour"].contains(section.id))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Scale.Space.s) {
                Disclosure(title: section.label, open: $expanded, tokens: tokens)
                if expanded {
                    Group {
                        if section.id == "detail" {
                            Button("Auto") { model.autoNoise() }
                                .kitButton(.link, tokens, busy: model.autoEditing == .noise)
                                .help("Auto noise reduction")
                                .accessibilityLabel("Auto noise reduction")
                        }
                        Button("Reset") { model.resetSection(section.id) }
                            .kitButton(.link, tokens)
                            .help(Text(verbatim: "Reset \(section.label)"))
                            .accessibilityLabel(Text(verbatim: "Reset \(section.label)"))
                    }
                    .font(.scale(.caption))
                    .transition(policy.fade)
                }
            }
            if expanded {
                VStack(alignment: .leading, spacing: 0) {
                    rows(controls(\.front))
                    if section.id == "light" { subjectLightRow }
                    // The core leaves "More" empty unless it hides two or more controls behind a front one (S10-A20).
                    let more = controls(\.more)
                    if !more.isEmpty {
                        Disclosure(title: "More", open: moreBinding, tokens: tokens, quiet: true)
                        if model.moreOpen.contains(section.id) {
                            VStack(alignment: .leading, spacing: 0) { rows(more) }.transition(policy.fade)
                        }
                    }
                }
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .task(id: model.reveal) {  // "Go to" a control of this section: open it and its "More"
            guard let id = model.reveal, section.controls.contains(where: { $0.id == id }) else { return }
            expanded = true
            if controls(\.more).contains(where: { $0.id == id }) { model.moreOpen.insert(section.id) }
        }
    }

    /// Subject light slider when the subject model is installed, else a line that says why it is not there.
    @ViewBuilder private var subjectLightRow: some View {
        if model.subjectModelAvailable {
            let control = EditModel.subjectLightControl
            SliderRow(model: model, control: control, tokens: tokens, value: model.value(control))
                .equatable()
                .contextMenu { Button("Reset") { if model.disabled == nil { model.reset(control) } } }
        } else {
            Text("Subject light is not available: its subject model is not installed.")
                .font(.scale(.caption))
                .foregroundStyle(tokens(.muted))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, Scale.Space.xs)
        }
    }

    /// Rotate, Crop and Straighten live in the Crop & rotate tool rather than the Fine-tune panel.
    static func isHiddenInPanel(_ control: PanelControl) -> Bool {
        switch control.kind {
        case .rotate, .crop: true
        default: control.id == "geometry.straighten"
        }
    }

    static func hasVisibleControls(_ section: PanelSection) -> Bool {
        section.controls.contains { !isHiddenInPanel($0) }
    }

    /// The section's controls in the core's layout order; unknown ids and geometry tool controls are skipped.
    private func controls(_ list: KeyPath<SectionLayout, [String]>) -> [PanelControl] {
        let items: [PanelControl]
        if let layout = model.layout?.sections.first(where: { $0.id == section.id }) {
            items = layout[keyPath: list].compactMap { id in section.controls.first { $0.id == id } }
        } else {
            items = section.controls.filter { list == \.front ? $0.front : !$0.front }
        }
        return items.filter { !Self.isHiddenInPanel($0) }
    }

    /// The rows, with a control's `group` heading ("Sharpening") above the first of a run that shares it.
    @ViewBuilder private func rows(_ list: [PanelControl]) -> some View {
        ForEach(Array(list.enumerated()), id: \.element.id) { i, control in
            if let group = control.group, i == 0 || list[i - 1].group != group {
                Text(verbatim: group).font(.scale(.label)).fontWeight(.semibold).foregroundStyle(tokens(.text))
                    .padding(.top, Scale.Space.xs)
                    .accessibilityAddTraits(.isHeader)
            }
            row(control)
        }
    }

    private var moreBinding: Binding<Bool> {
        Binding(
            get: { model.moreOpen.contains(section.id) },
            set: { open in
                if open { model.moreOpen.insert(section.id) } else { model.moreOpen.remove(section.id) }
            })
    }

    private func row(_ control: PanelControl) -> some View {
        PanelControlRow(model: model, control: control, tokens: tokens)
    }
}

/// A native slider with label, value text and accessibility value (S14 §2.13 item 6, S10 §2.2):
/// - arrows move by the panel step and ⇧-arrows by 10 steps, committing 600 ms after the last nudge;
/// - Backspace or a double-click resets;
/// - clicking the value opens a field that commits on Enter and reverts on Esc or when focus leaves.
struct SliderRow: View, Equatable {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    /// The document's value, read by the parent, so this row does not depend on the whole document.
    let value: Double
    /// The Edit view's focus, on the panel's first slider only (its entry stop).
    var entry: FocusState<FocusStop?>.Binding? = nil
    /// The value is shown as a percent of 1 ("100 %"), for Strength.
    var percent = false
    /// A fine-tune field's total text, tick, spoken value and lock, read by the parent; nil for any other slider.
    var fine: EditModel.FineRead? = nil
    @State private var typing = false
    @State private var typed = ""
    /// The knob's own position while it is dragged, so it glides while the document keeps the stepped value.
    @State private var live: Double?
    @State private var gesturing = false
    /// Counts double-click resets: the knob glides back for those, and for nothing else.
    @State private var resets = 0
    @FocusState private var fieldFocused: Bool

    nonisolated static func == (a: SliderRow, b: SliderRow) -> Bool {
        // The theme too: a switch of theme, or the palette arriving at start-up, must redraw the row.
        a.control == b.control && a.value == b.value && a.percent == b.percent && a.fine == b.fine
            && a.tokens.variant == b.tokens.variant && (a.tokens.palette == nil) == (b.tokens.palette == nil)
    }

    /// Nothing is written while a photo opens: the document is still the last one's.
    private func write(_ change: () -> Void) { if model.disabled == nil { change() } }

    private func glideBack() {
        write {
            resets += 1
            model.reset(control)
        }
    }

    var body: some View {
        if case .slider(let d, let hi, let lo, let step) = control.kind {
            let text = fine?.text ?? (percent ? "\(Int((value * 100).rounded())) %" : EditModel.format(value, step: step))
            let differs = fine.map { $0.own.map { abs($0) > 1e-9 } ?? false } ?? (abs(value - (d ?? 0)) >= step / 2)
            HStack(spacing: Scale.Space.xs) {
                HStack(spacing: Scale.Space.s) {
                    // A long name ("Noise reduction, detail") wraps to a second line instead of being cut off.
                    Text(verbatim: control.short ?? control.label)
                        .lineLimit(2)
                        .foregroundStyle(tokens(.muted))
                        .truncationMode(.tail)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(width: PanelView.labelWidth, alignment: .leading)
                        .contentShape(.rect)
                        .onTapGesture(count: 2) { glideBack() }
                        .help(Text(verbatim: control.label + (control.fields.isEmpty ? "" : " · double-click to reset")))
                    Ringed(tokens: tokens, entry: entry) {
                        Knob(
                            shown: live ?? value, range: lo...hi, label: control.label,
                            set: { next in
                                write {
                                    if gesturing { live = next }
                                    model.change(control, to: next)
                                }
                            },
                            editing: { editing in
                                gesturing = editing
                                if !editing { live = nil }
                                model.gesture(editing)
                            }
                        )
                        .motion(.move, value: resets)
                        .accessibilityValue(Text(verbatim: fine?.a11y ?? text))
                        // Without `step:` VoiceOver's own increment is not the panel step: adjust by one step.
                        .accessibilityAdjustableAction { dir in
                            write { model.nudge(control, steps: dir == .increment ? 1 : -1) }
                        }
                        // A slider removed mid-drag (photo switch, fold closed) never sends the end of its gesture.
                        .onDisappear {
                            if gesturing {
                                gesturing = false
                                live = nil
                                model.gesture(false)
                            }
                        }
                        .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .delete]) { press in
                            let by = press.modifiers.contains(.shift) ? 10 : 1
                            write {
                                switch press.key {
                                case .leftArrow, .downArrow: model.nudge(control, steps: -by)
                                case .rightArrow, .upArrow: model.nudge(control, steps: by)
                                default: model.reset(control)
                                }
                            }
                            return .handled
                        }
                    }
                    // The tick sits in its own strip under the track, never on the knob; it is hidden while the knob is on it.
                    .padding(.bottom, fine == nil ? 0 : 5)
                    .overlay(alignment: .bottom) {
                        if let tick = fine?.tick, hi > lo, abs((live ?? value) - tick) >= step / 2 {
                            SliderTick(fraction: (tick - lo) / (hi - lo), tokens: tokens)
                        }
                    }
                }
                if typing {
                    TextField(text: $typed) { Text(verbatim: control.label) }
                        .labelsHidden()
                        .textFieldStyle(.plain)
                        .multilineTextAlignment(.trailing)
                        .monospacedDigit()
                        .focused($fieldFocused)
                        .onAppear { fieldFocused = true }
                        .onSubmit {
                            // A percent field is typed in percent ("100"), the control's unit is 0–1.5.
                            let number = Double(typed.replacingOccurrences(of: "%", with: "").trimmingCharacters(in: .whitespaces))
                            write { model.type(control, percent ? number.map { String($0 / 100) } ?? typed : typed) }
                            typing = false
                        }
                        .onExitCommand { typing = false }
                        .onDisappear { model.fieldEditing = false }
                        .onChange(of: fieldFocused) { _, focused in
                            if !focused { typing = false }
                        }
                        .frame(width: PanelView.valueWidth, height: UIPolicy.minimumTarget)
                        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
                } else {
                    Button {
                        typed = fine?.text ?? (percent ? "\(Int((value * 100).rounded()))" : EditModel.format(value, step: step))
                        typing = true
                    } label: {
                        Text(verbatim: text).monospacedDigit()
                            .frame(width: PanelView.valueWidth, height: UIPolicy.minimumTarget, alignment: .trailing)
                    }
                    .ringButton(tokens)
                    .accessibilityLabel(Text(verbatim: "Type a value for \(control.label)"))
                }
                // Always there, so the row keeps its width and height.
                Group {
                    if fine?.locked == true {
                        PresetLock(tokens: tokens)
                    } else if differs && !control.fields.isEmpty {
                        Button("Reset", systemImage: "arrow.counterclockwise") { write { model.reset(control) } }
                            .font(.scale(.caption))
                            .kitButton(.icon(), tokens)
                            .accessibilityLabel(Text(verbatim: "Reset \(control.label)"))
                            .help("Reset")
                    }
                }
                .frame(width: UIPolicy.minimumTarget, height: UIPolicy.minimumTarget)
            }
            .disabled(fine?.locked == true)
            .onChange(of: typing) { _, now in model.fieldEditing = now }
        }
    }
}

/// The native slider at `shown`. `Animatable`, because AppKit's slider jumps to a new value: inside an animation SwiftUI
/// hands it every step on the way. Without one (tracking, keys, another photo) it is simply at its value.
private struct Knob: View, Animatable {
    var shown: Double
    let range: ClosedRange<Double>
    let label: String
    let set: (Double) -> Void
    let editing: (Bool) -> Void

    nonisolated var animatableData: Double {
        get { shown }
        set { shown = newValue }
    }

    var body: some View {
        // No `step:`: the model snaps the value, the knob follows the pointer.
        Slider(value: Binding(get: { shown }, set: { set($0) }), in: range) {
            Text(verbatim: label)
        } onEditingChanged: {
            editing($0)
        }
        .labelsHidden()
    }
}

/// The preset's value on a fine-tune slider: a short mark under the track.
private struct SliderTick: View {
    let fraction: Double
    let tokens: Tokens
    /// About half the knob: the knob's centre stops this far from each end of the track.
    private let inset = 10.0

    var body: some View {
        GeometryReader { geo in
            Rectangle().fill(tokens(.muted)).frame(width: 1.5, height: 5)
                .position(x: inset + fraction * (geo.size.width - 2 * inset), y: geo.size.height - 2.5)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// The histogram's own view, so a reply that sets it does not re-run `PanelView`.
struct HistogramBox: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View { HistogramView(histogram: model.histogram, tokens: tokens) }
}

/// Over the action bar: the running paste, apply or Auto batch with Cancel (Tauri `TopBar.tsx`), then the last batch's
/// line with Undo and its skipped photos (Tauri `ActionBar.tsx`).
struct BatchLine: View {
    let app: AppModel
    let tokens: Tokens
    @State private var details = false
    @Environment(\.uiPolicy) private var policy

    private func label(_ p: JobProgress) -> String? {
        switch p.kind {
        case .pasteBatch: "Pasting…"
        case .applyPresetBatch: "Applying…"
        case .autoBatch: "Auto…"
        default: nil
        }
    }

    var body: some View {
        let running = app.jobs.values.sorted { $0.job < $1.job }.first { label($0) != nil }
        VStack(spacing: 0) {
            if running != nil || app.editBatch != nil {
                Group {
                    if let running, let text = label(running) {
                        JobChip(label: text, progress: running, tokens: tokens) { app.cancel(running.job) }
                    } else if let note = app.editBatch {
                        HStack(spacing: Scale.Space.s) {
                            NoticeLine(kind(note), note.text, tokens)
                            if let r = note.report, !r.skipped.isEmpty {
                                Button("Show details") { details = true }.kitButton(.link, tokens)
                            }
                            if let r = note.report, !r.changed.isEmpty, !note.undone {
                                Button("Undo") { app.undoBatch(inEdit: true) }.kitButton(.link, tokens)
                            }
                        }
                        .font(.scale(.label))
                        .accessibilityElement(children: .contain)
                    }
                }
                .padding(.horizontal, Scale.Space.m)
                .padding(.vertical, Scale.Space.xs)
                .background(tokens(.surface), in: .capsule)
                .overlay { Capsule().strokeBorder(tokens(.line)).allowsHitTesting(false) }
                .sheet(isPresented: $details) { SkippedSheet(report: app.editBatch?.report) }
                .transition(policy.slide(from: .bottom))
            }
        }
        .motion(.standard, value: running != nil)
        .motion(.standard, value: app.editBatch?.text)
    }

    /// What the line says, as a symbol: skipped photos are a warning; a finished batch that changed some is a success.
    private func kind(_ note: BatchNote) -> NoticeKind {
        guard let report = note.report else { return .info }
        if !report.skipped.isEmpty { return .warning }
        return report.changed.isEmpty ? .info : .success
    }
}

/// Under the histogram: the two clipping switches and the camera settings line (Tauri `Info.tsx`).
struct InfoLines: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.m) {
                Text("Clipping").accessibilityHidden(true)
                Spacer(minLength: 0)
                Toggle("Highlights", isOn: $model.clipHighlights)
                    .accessibilityLabel("Highlight clipping")
                    .help("Highlight clipping (J)")
                Toggle("Shadows", isOn: $model.clipShadows)
                    .accessibilityLabel("Shadow clipping")
                    .help("Shadow clipping (J)")
            }
            .toggleStyle(.switch)
            .controlSize(.mini)
            .disabled(model.current == nil)
            Text(verbatim: Self.exif(model.meta).isEmpty ? " " : Self.exif(model.meta))
                .lineLimit(1).truncationMode(.tail)
                .help(Self.exif(model.meta))
                .accessibilityLabel("Camera settings")
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(.muted))
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.bottom, Scale.Space.s)
    }

    /// "ILCE-6100 · 35 mm · f/1.8 · 1/250 s · ISO 100": only what the file has (Tauri `exifLine`). Display only.
    static func exif(_ m: Meta?) -> String {
        guard let m else { return "" }
        let shutter = m.shutterS.map { $0 >= 1 ? "\(num($0)) s" : "1/\(Int((1 / $0).rounded())) s" }
        return [
            m.camera ?? m.model, m.lens, m.focalMm.map { "\(num($0)) mm" }, m.aperture.map { "f/\(num($0))" }, shutter,
            m.iso.map { "ISO \($0)" },
        ]
        .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// A number as JavaScript prints it: 35, not 35.0.
    private static func num(_ d: Double) -> String { d == d.rounded() && abs(d) < 1e15 ? String(Int(d)) : "\(d)" }
}

struct HistogramView: View {
    let histogram: Histogram?
    let tokens: Tokens

    var body: some View {
        Canvas { ctx, size in
            guard let h = histogram, let top = h.luma.max(), top > 0 else { return }
            for (bins, token) in [(h.r, Token.danger), (h.g, .success), (h.b, .info), (h.luma, .text)] {
                guard bins.count > 1 else { continue }
                var path = Path()
                path.move(to: CGPoint(x: 0, y: size.height))
                for (i, n) in bins.enumerated() {
                    let x = size.width * Double(i) / Double(bins.count - 1)
                    path.addLine(to: CGPoint(x: x, y: size.height * (1 - min(1, Double(n) / Double(top)))))
                }
                path.addLine(to: CGPoint(x: size.width, y: size.height))
                ctx.fill(path, with: .color(tokens(token).opacity(0.35)))
            }
        }
        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
        .accessibilityLabel("Histogram")
    }
}

struct FilmstripView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: 0) {
            // Beside the photos, not among them, so no tile moves.
            if let error = model.itemsError {
                HStack(spacing: Scale.Space.s) {
                    NoticeLine(.error, error, tokens).lineLimit(3)
                    Button("Try again") { Task { await model.app.loadItems() } }.kitButton(.secondary, tokens)
                }
                .padding(.horizontal, Scale.Space.m)
                .frame(maxWidth: model.items.isEmpty ? .infinity : 360)
            }
            ScrollViewReader { scroller in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: Scale.Space.xs) {
                        ForEach(model.items) { item in
                            FilmTile(model: model, item: item, tokens: tokens) { pick(item) }
                        }
                    }
                    .padding(.horizontal, Scale.Space.s)
                    .padding(.vertical, Scale.Space.s)
                }
                // The open photo stays in sight, at once: the arrow keys change it.
                .onChange(of: model.current?.id, initial: true) { _, id in if let id { scroller.scrollTo(id) } }
            }
        }
        .focusable()
        .focused(focus, equals: .filmstrip)
        .focusEffectDisabled() // ponytail: no region ring until the accessibility pass
        .onKeyPress(keys: [.tab, EditView.backTab]) { tab($0, .filmstrip) }
        .onKeyPress { model.app.key($0, focus: .filmstrip) }
    }

    /// Click opens the photo alone, ⌘-click adds or drops one (not the open photo), ⇧-click selects the range from the
    /// anchor (Tauri `Edit.tsx` `pick`). The selection is Library's.
    private func pick(_ item: Item) {
        let app = model.app
        let mods = NSEvent.modifierFlags
        // ⌘ and ⇧ leave the focus on the open photo, so leaving Edit and coming back keeps it open.
        if let open = model.current, mods.contains(.command) || mods.contains(.shift) {
            if app.selection.cursor != open.itemId { app.selection.focus(open.itemId) }
            policy.easeIfClicked(.standard) {
                if mods.contains(.command) {
                    if item.key != open.key { app.selection.toggle(item.itemId, in: app.items) }
                } else {
                    app.selection.selectRange(to: item.itemId, in: app.items)
                }
            }
        } else {
            model.pick(item)
        }
    }
}

/// One photo of the filmstrip. No focus ring: the strip takes the focus as a whole (arrow keys move the photo), and the
/// current photo's stroke shows where you are.
private struct FilmTile: View {
    let model: EditModel
    let item: Item
    let tokens: Tokens
    let pick: () -> Void
    /// The last picture, kept while an edit's new one is drawn.
    @State private var last: NSImage?
    @State private var failed = false

    var body: some View {
        let image = model.thumbs[item.key]
        let current = model.current?.key == item.key
        let selected = model.app.selection.contains(item.key)
        Button(action: pick) {
            FadeImage(
                image: image ?? last, failed: failed, contentMode: .fill, cornerRadius: Scale.Radius.medium, tokens: tokens
            )
            .frame(width: 96, height: 64)
            .overlay(alignment: .topTrailing) {
                if selected && !current {
                    Image(systemName: "checkmark.circle.fill").font(.scale(.body))
                        .foregroundStyle(tokens(.onAccent), tokens(.accent)).padding(Scale.Space.xs)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if item.offline {
                    HintChip("Offline", symbol: "externaldrive.badge.xmark", tokens).padding(Scale.Space.xs / 2)
                }
            }
            .overlay {
                if current || selected {
                    RoundedRectangle(cornerRadius: Scale.Radius.medium)
                        .strokeBorder(tokens(.info), lineWidth: current ? 2 : 1)
                }
            }
        }
        .kitButton(.tile, tokens)
        .help(Text(verbatim: item.name))
        .accessibilityLabel(Text(verbatim: item.name + (item.offline ? ", offline" : "")))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .onChange(of: image, initial: true) { _, now in if let now { last = now } }
        // Asks again when an edit drops the thumbnail, so the tile shows the edited look.
        .task(id: image == nil) {
            guard image == nil else { return }
            failed = false
            await model.thumbnail(item)
            if !Task.isCancelled { failed = model.thumbs[item.key] == nil && last == nil }
        }
    }
}
