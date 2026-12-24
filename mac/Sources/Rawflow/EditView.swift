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
            if model.cropping || model.retouching || model.panel != nil { stops.insert(.rightPanel) }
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
        .onChange(of: model.retouching) { if !model.cropping { focus = .photo } }
        // Space presses the crop and retouch panels' buttons; anywhere else it is the hand tool (`CanvasScroll`).
        .onChange(of: (model.cropping || model.retouching) && focus == .rightPanel, initial: true) { _, on in
            model.toolPanelFocused = on
        }
        // This runs before the focused view's own keys: Return in a tool's panel is that panel's.
        .onKeyPress(keys: [.return, .escape]) { press in
            guard model.cropping || model.retouching, press.key == .escape || focus != .rightPanel else { return .ignored }
            return model.app.key(press, focus: .other)
        }
        // ⌃1 to ⌃5 work wherever the focus is, except in a text field.
        .onKeyPress(keys: ["1", "2", "3", "4", "5"], phases: .down) { press in
            press.modifiers.contains(.control) ? model.app.key(press, focus: .other) : .ignored
        }
    }

    /// The controls of the crop or the retouch tool while it is on, else the tabs.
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
            RailItem(symbol: "slider.horizontal.3", label: "Adjust", on: true),
            RailItem(
                symbol: "crop.rotate", label: "Crop & rotate", key: "tool.crop", on: model.cropping, off: model.controlsOff
            ) { model.toggleCropping() },
            RailItem(
                symbol: "bandage", label: "Retouch", key: "tool.retouch", on: model.retouching, off: model.controlsOff
            ) { model.toggleRetouching() },
            RailItem(
                symbol: "eyedropper", label: "White balance picker", key: "tool.wb_picker", on: model.picking,
                off: model.controlsOff
            ) { model.togglePicking() },
            RailItem(symbol: "scope", label: "Focus peek", on: model.focusPeek, off: model.current == nil) {
                model.toggleFocusPeek()
            },
            RailItem(
                symbol: "square.split.2x1", label: "Before and after split", key: "view.split", on: model.split,
                off: model.current == nil, tip: " · hold \\ for before"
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
            case .leave where !model.cropping && !model.retouching: focus = .photo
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

extension View {
    /// One fold of the right panel: the inset every row shares. Its header draws the line.
    func panelFold(_ tokens: Tokens) -> some View { padding(.horizontal, PanelView.rowPadding) }
}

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
    fileprivate func foldKeys(_ open: Binding<Bool>) -> some View {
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
    fileprivate func open(_ section: String) -> Binding<Bool> {
        Binding(
            get: { self.openSections.contains(section) },
            set: { if $0 { self.openSections.insert(section) } else { self.openSections.remove(section) } })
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
        if model.isZoomedIn && !model.cropping && !model.picking && !model.retouchOnCanvas {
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
                    GeometryReader { geo in
                        photo(geo.size)
                            .onChange(of: geo.size, initial: true) { _, size in model.setViewport(size, scale: scale) }
                    }
                    StraightenDial(model: model, tokens: tokens)
                        .frame(maxWidth: 460)
                        .padding(.top, Scale.Space.s)
                }
                .padding(Scale.Space.m)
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
        .onChange(of: model.retouchOnCanvas) { _, _ in syncCursor() }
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
                PickOverlay(size: rect.size, frame: frame, zoom: model.pickZoom, tokens: tokens) {
                    model.pickWhite($0.x, $0.y)
                }
                HintChip("Click a grey area · scroll zooms the loupe · Enter picks the centre", symbol: "eyedropper", tokens)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                    .padding(Scale.Space.s)
                    .allowsHitTesting(false)
            }
            if model.retouchOnCanvas, model.frame != nil {
                RetouchOverlay(model: model, tokens: tokens) { focus.wrappedValue = .photo }
            }
            if model.spaceHeld || (model.isZoomedIn && !model.cropping && !model.picking && !model.retouchOnCanvas) {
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
            barButton(
                "Apply previous photo's edits", "arrow.uturn.forward.square", key: "edit.apply_previous",
                help: EditView.tip("Apply previous photo's edits", "edit.apply_previous", model.app.router)
                    + " · leaves what you copied alone"
            ) { model.app.applyPrevious() }
                .disabled(model.controlsOff || model.app.batchRunning || model.app.previousPhoto == nil)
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
                    if bareSpace && model.app.view == .edit && !typing && !modal && !model.toolPanelFocused {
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
                guard let self, let model, let at = self.pointer else { return false }
                if model.picking {
                    model.pickZoom(by: exp(dy * (precise ? 0.01 : 0.1)))
                    return true
                }
                guard model.canZoom else { return false }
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

/// Focus peaking, as on a camera: the in-focus edges (`score >= map.sharp`) of the displayed photo, drawn in green.
struct FocusOverlay: View {
    let map: FocusMap
    let photoRect: CGRect
    let containerSize: CGSize
    private static let tint = Color(.sRGB, red: 0.1, green: 1, blue: 0.2)

    var body: some View {
        Canvas { ctx, _ in
            var path = Path()
            for rect in FocusMapLayout.sharpRects(in: map, photoRect: photoRect) { path.addRect(rect) }
            ctx.fill(path, with: .color(Self.tint))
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
    let frame: CGImage
    let zoom: Double
    let tokens: Tokens
    let pick: (CGPoint) -> Void
    @State private var inside = false
    @State private var at: CGPoint?

    var body: some View {
        Rectangle().fill(.clear)
            .frame(width: size.width, height: size.height)
            .contentShape(.rect)
            .onHover { hovering in
                // push and pop stay paired: one push per enter, one pop per exit or removal
                if hovering, !inside { NSCursor.crosshair.push() } else if !hovering, inside { NSCursor.pop() }
                inside = hovering
            }
            .onContinuousHover { phase in
                if case .active(let p) = phase { at = p } else { at = nil }
            }
            .onDisappear { if inside { NSCursor.pop() } }
            .onTapGesture { pick(unitPoint($0, in: CGRect(origin: .zero, size: size))) }
            .overlay(alignment: .topLeading) {
                if let at {
                    PickLoupe(frame: frame, photo: size, at: at, zoom: zoom, tokens: tokens)
                        .offset(PickLoupe.corner(for: at, in: size))
                        .allowsHitTesting(false)
                }
            }
            .accessibilityHidden(true)
    }
}

/// The picker's magnifier: the shown frame around the pointer, enlarged, with the exact pixel marked. It follows the
/// pointer without easing, and sits up and to the right of it unless the photo's edge is in the way.
private struct PickLoupe: View {
    let frame: CGImage
    let photo: CGSize
    let at: CGPoint
    let zoom: Double
    let tokens: Tokens
    static let side: CGFloat = 132
    private static let gap: CGFloat = Scale.Space.l

    /// Where the loupe's top-left corner goes for a pointer at `at`.
    static func corner(for at: CGPoint, in photo: CGSize) -> CGSize {
        let right = at.x + gap + side <= photo.width
        let up = at.y - gap - side >= 0
        return CGSize(width: right ? at.x + gap : at.x - gap - side, height: up ? at.y - gap - side : at.y + gap)
    }

    var body: some View {
        Canvas { ctx, box in
            let centre = CGPoint(x: box.width / 2, y: box.height / 2)
            // The whole photo, enlarged, placed so the pointer's spot is at the loupe's centre.
            let rect = CGRect(
                x: centre.x - at.x * zoom, y: centre.y - at.y * zoom, width: photo.width * zoom, height: photo.height * zoom)
            ctx.draw(Image(decorative: frame, scale: 1).interpolation(.none), in: rect)
            // The mark: a small open square, dark inside light so it shows on any photo.
            let mark = CGRect(x: centre.x - 4, y: centre.y - 4, width: 8, height: 8)
            ctx.stroke(Path(mark.insetBy(dx: -1, dy: -1)), with: .color(tokens(.bg)), lineWidth: 1)
            ctx.stroke(Path(mark), with: .color(tokens(.text)), lineWidth: 1)
        }
        .frame(width: Self.side, height: Self.side)
        .background(tokens(.photoSurround))
        .clipShape(.circle)
        .overlay { Circle().strokeBorder(tokens(.text), lineWidth: 2) }
        .overlay { Circle().strokeBorder(tokens(.bg), lineWidth: 1).padding(-1) }
        .overlay(alignment: .bottom) {
            Text(verbatim: "\(Int(zoom.rounded()))×").font(.scale(.caption)).monospacedDigit()
                .foregroundStyle(tokens(.text))
                .padding(.horizontal, Scale.Space.xs)
                .background(tokens(.surface), in: .capsule)
                .offset(y: Scale.Space.l)
        }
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
    /// The Edit view's focus: the tabs are the right panel's entry stop.
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @FocusState private var at: PanelStop?
    /// Where the focus goes once its section, just opened, is on screen.
    @State private var landing: PanelStop?

    /// The rows' text size: the wireframe's 12 px body (design/wireframes/v2-edit-compact.html).
    static let fontSize = Scale.Text.label.rawValue
    static let valueWidth = PanelGrid.value
    static let rowPadding = Scale.Space.m
    /// Tauri's 288 px column (`Edit.tsx`).
    static let width: CGFloat = 288
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        ScrollViewReader { scroller in
            VStack(alignment: .leading, spacing: 0) {
                // Not off with the controls: the tab can be switched while a photo loads. It is the panel's entry stop.
                PanelTabBar(selection: $model.panelTab, tokens: tokens, focus: focus)
                    .padding(.horizontal, Self.rowPadding)
                    .padding(.vertical, Scale.Space.xs)
                if let off = model.offReason { offLine(off) }
                ScrollView { content }
                    .task(id: model.reveal) {  // "Go to": the sections open first (`SectionView`), then the row is brought in
                        guard let id = model.reveal else { return }
                        try? await Task.sleep(for: .milliseconds(150))
                        policy.withMotion(.move) { scroller.scrollTo(id, anchor: .center) }
                        model.reveal = nil
                    }
                    .clipped()
            }
            .environment(\.panelFocus, $at)
            .onKeyPress { key($0, scroller) }
            .onChange(of: model.openSections) {
                guard let stop = landing else { return }
                landing = nil
                stand(on: stop, scroller)
            }
        }
        .font(.scale(.label))
    }

    @ViewBuilder private var content: some View {
        VStack(alignment: .leading, spacing: 0) {
            if model.current == nil && model.panelTab != .look {
                StateCard(
                    tokens: tokens, icon: "photo", title: "No photo open",
                    message: model.panelTab == .details
                        ? "Choose a photo to see its details."
                        : model.panelTab == .history ? "Choose a photo to see its steps." : "Choose a photo to adjust it.")
            } else {
                if model.panelTab == .look || model.panelTab == .fineTune {
                    if model.current != nil { CloseUpsFold(model: model, tokens: tokens) }
                    PhotoNotesFold(model: model, tokens: tokens)
                }
                switch model.panelTab {
                case .look: LookPanel(model: model, tokens: tokens)
                case .fineTune: fineTune
                case .details: DetailsPanel(model: model, tokens: tokens)
                case .history: HistoryList(model: model, tokens: tokens).disabled(model.controlsOff)
                }
            }
        }
    }

    // MARK: Keys

    /// The keys that move the focus or the tab. SwiftUI asks an ancestor before the focused view, so what a control does
    /// itself is left to it here.
    private func key(_ press: KeyPress, _ scroller: ScrollViewProxy) -> KeyPress.Result {
        // A text field in the panel (a value, the preset search, the details filter) keeps every key.
        if model.fieldEditing || NSApp.keyWindow?.firstResponder is NSText { return .ignored }
        // A point of the tone curve moves with every arrow, and has its own Tab and Esc.
        let onPoint = at == nil && model.curveFocus != nil
        switch PanelKey(KeyCombo(press)) {
        case .control where onPoint, .region where onPoint, .leave where onPoint: return .ignored
        case .control(let by):
            if let next = PanelStops.control(from: at, by: by, in: model.panelStops) {
                stand(on: next, scroller)
            } else if by < 0 {
                focus.wrappedValue = .rightPanel
            }
        case .section(let by):
            if let next = PanelStops.header(from: at, by: by, in: model.panelStops) { stand(on: next, scroller) }
        case .leave: focus.wrappedValue = .photo
        case .tab(let i):
            model.panelTab = PanelTab.allCases[i]
            focus.wrappedValue = .rightPanel
        case .region:
            // With Full Keyboard Access, AppKit's own loop reaches what the arrows do not: cards and fields in Look and
            // Details, and in Fine-tune the buttons, menu and folds. There the tab bar still goes to the next region.
            if NSApp.isFullKeyboardAccessEnabled, model.panelTab != .fineTune || focus.wrappedValue != .rightPanel {
                return .ignored
            }
            return tab(press, .rightPanel)
        case .step, .enter, .reset, nil: return .ignored
        }
        return .handled
    }

    /// Focuses a stop and brings it in sight, at once; a control in a closed section after the section has opened.
    private func stand(on stop: PanelStop, _ scroller: ScrollViewProxy) {
        if stop.control != nil, !model.openSections.contains(stop.section) {
            landing = stop
            model.openSections.insert(stop.section)
        } else {
            at = stop
            scroller.scrollTo(stop)
        }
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

    // MARK: Fine-tune tab: the info lines, histogram, the sections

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
            Text("Adjustments").font(.scale(.heading)).foregroundStyle(tokens(.text)).accessibilityAddTraits(.isHeader)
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

/// The History tab: every step of the open photo's edit, newest first as the core lists it. A click goes back to one.
struct HistoryList: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: "Steps, newest first", tokens: tokens)
            rows
                .loading(model.opening && model.history.isEmpty, label: "Reading the history…") {
                    SkeletonRow(tokens: tokens)
                }
        }
        .padding(PanelView.rowPadding)
        .environment(\.panelSection, "history")
    }

    private var rows: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let error = model.historyError {
                HStack {
                    NoticeLine(.error, error, tokens)
                    Button("Try again") { Task { await model.rereadPhoto() } }.kitButton(.link, tokens)
                }
            } else if model.history.isEmpty {
                Text("No edits yet. Each change you make is listed here, and a click goes back to it.")
                    .foregroundStyle(tokens(.muted)).fixedSize(horizontal: false, vertical: true)
                    .frame(minHeight: UIPolicy.minimumTarget)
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
                .panelStop(String(row.entry.seq), ring: tokens)
                .onPanelKey {
                    if $0 == .enter { model.restore(row.entry.seq) }
                    return $0 == .enter
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A fold's heading, with the keys of one. A click eases the change, a key makes it at once.
struct Disclosure: View {
    let title: String
    @Binding var open: Bool
    let tokens: Tokens

    var body: some View { PanelSectionHeader(title: title, open: $open, tokens: tokens).foldKeys($open) }
}

/// Top-of-Fine-tune "Suggested" group: the 4 controls most used on this trip (or device-wide fallback),
/// reusing the standard panel control rows.
struct SuggestedSectionView: View {
    @Bindable var model: EditModel
    let controls: [PanelControl]
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Disclosure(title: "Suggested", open: model.open("suggested"), tokens: tokens).panelStop(nil)
            if model.openSections.contains("suggested") {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(controls) { control in
                        PanelControlRow(
                            model: model, control: control, tokens: tokens, scrollId: "suggested.\(control.id)")
                    }
                }
                .padding(.bottom, Scale.Space.s)
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .environment(\.panelSection, "suggested")
    }
}

/// One standard control row shared by `SectionView` and `SuggestedSectionView`.
struct PanelControlRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    var scrollId: String? = nil

    /// Nothing is written while a photo opens: the document is still the last one's.
    private func write(_ change: () -> Void) { if model.disabled == nil { change() } }

    private var isSlider: Bool { if case .slider = control.kind { true } else { false } }

    var body: some View {
        // "?" on top-level rows with fields; HSL and split children have none.
        HelpColumn(model: model, control: control.fields.isEmpty ? nil : control, tokens: tokens, inline: isSlider) { rowBody }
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
            SliderRow(
                model: model, control: control, tokens: tokens, value: model.value(control), explain: !control.fields.isEmpty,
                fine: model.fineRead(control))
                .equatable()
        case .switch(let d):
            let own = DocPath.get(model.doc, control.id).flatMap { if case .bool(let b) = $0 { b } else { nil } }
            let on = model.switchShown(control) ?? own ?? d
            let locked = model.switchLocked(control)
            PanelRow(
                control: control, tokens: tokens, wide: true, locked: locked, changed: (own ?? d) != d,
                reset: { write { model.reset(control) } }
            ) {
                Toggle(isOn: Binding(get: { on }, set: { next in write { model.setToggle(control, next) } })) {
                    Text(verbatim: control.label)
                }
                .labelsHidden()
                .toggleStyle(.switch)
                .controlSize(.mini)
                .frame(width: PanelGrid.value, alignment: .trailing)
            }
            .disabled(locked)
            .panelStop(control.id, ring: tokens)
            .onPanelKey { key in
                switch key {
                case .step(let by) where abs(by) == 1: write { if on != (by > 0) { model.setToggle(control, by > 0) } }
                case .enter: write { model.setToggle(control, !on) }
                case .reset: write { model.reset(control) }
                default: return false
                }
                return true
            }
        case .choice(let d, let options):
            let chosen = DocPath.get(model.doc, control.id)?.string ?? d
            PanelRow(
                control: control, tokens: tokens, changed: chosen != d, reset: { write { model.reset(control) } }
            ) {
                Picker(selection: Binding(get: { chosen }, set: { next in write { model.setChoice(control, next) } })) {
                    ForEach(options, id: \.value) { Text(verbatim: $0.label).tag($0.value) }
                } label: {
                    Text(verbatim: control.label)
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .panelStop(control.id, ring: tokens)
            .onPanelKey { key in
                switch key {
                case .step(let by) where abs(by) == 1:
                    let next = (options.firstIndex { $0.value == chosen } ?? 0) + Int(by)
                    if options.indices.contains(next) { write { model.setChoice(control, options[next].value) } }
                case .reset: write { model.reset(control) }
                default: return false
                }
                return true
            }
        case .hsl(let tabs): HslRow(model: model, control: control, tabs: tabs, tokens: tokens)
        case .splitTone(let controls): SplitToneRow(model: model, control: control, controls: controls, tokens: tokens)
        case .wbPicker: WbPickerRow(model: model, control: control, tokens: tokens)
        case .curve: CurveRow(model: model, control: control, tokens: tokens)
        // Auto is in the section's header, Rotate and Crop in the crop tool, Retouch in its own (`SectionView.isHiddenInPanel`).
        case .auto, .rotate, .crop, .retouch: EmptyView()
        }
    }
}

/// A row beside the panel's last column. In learning mode the column is kept on every row, with or without a "?", so the
/// sliders line up.
private struct HelpColumn<Row: View>: View {
    let model: EditModel
    let control: PanelControl?
    let tokens: Tokens
    /// A slider has its "?" beside its name and runs the whole width: no column.
    var inline = false
    @ViewBuilder let row: Row
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(alignment: .top, spacing: Scale.Space.xs) {
            row.frame(maxWidth: .infinity, alignment: .leading)
            if model.learningMode, !inline {
                ZStack {
                    Color.clear
                    if let control { ExplainButton(model: model, control: control, tokens: tokens) }
                }
                .frame(width: PanelGrid.help, height: PanelGrid.rowHeight)
                .transition(policy.fade)
            }
        }
        .motion(model.learningMode ? .standard : .exit, value: model.learningMode)
    }
}

/// The grid of a row (`PanelGrid`): label, what the control draws up to the end of the value column, reset. The reset
/// column is always there: a reset button once the photo has its own value, a lock while the preset holds the control.
private struct PanelRow<Content: View>: View {
    let control: PanelControl
    let tokens: Tokens
    /// The label takes the space of a slider too: a switch has none.
    var wide = false
    /// Two lines: the label and reset, then the content across the row (sliders).
    var stacked = false
    var locked = false
    let changed: Bool
    let reset: () -> Void
    /// A double-click on the label; nil is `reset`.
    var glide: (() -> Void)?
    /// Stacked rows: what follows the name ("?"), and what sits at the right of the title line (value, step arrows).
    var beside: AnyView?
    var trailing: AnyView?
    @ViewBuilder let content: Content

    var body: some View {
        if stacked {
            // A slider: its name, "?", value and reset on one line, then the slider across the whole row, so a small
            // move of the knob is a small change.
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: Scale.Space.xs) {
                    label(control.label)
                    beside
                    Spacer(minLength: 0)
                    trailing
                    resetSlot
                }
                .frame(height: Self.titleHeight)
                HStack(spacing: Scale.Space.xs) { content }.frame(height: PanelGrid.rowHeight)
            }
        } else {
            HStack(spacing: Scale.Space.xs) {
                label(control.short ?? control.label)
                    .frame(maxWidth: wide ? .infinity : PanelGrid.label, alignment: .leading)
                    .frame(width: wide ? nil : PanelGrid.label)
                content
                resetSlot
            }
            .frame(height: PanelGrid.rowHeight)
        }
    }

    private static var titleHeight: CGFloat { PanelGrid.rowHeight }

    private func label(_ text: String) -> some View {
        Text(verbatim: text)
            .lineLimit(1)
            .truncationMode(.tail)
            .foregroundStyle(tokens(.muted))
            .contentShape(.rect)
            .onTapGesture(count: 2) { (glide ?? reset)() }
            .help(Text(verbatim: control.label + (control.fields.isEmpty ? "" : " · double-click to reset")))
    }

    private var resetSlot: some View {
        ZStack {
            Color.clear
            if locked {
                Image(systemName: "lock.fill").font(.scale(.caption)).foregroundStyle(tokens(.muted))
                    .help("From the preset")
                    .accessibilityLabel("From the preset")
            } else if changed, !control.fields.isEmpty {
                Button("Reset", systemImage: "arrow.counterclockwise", action: reset)
                    .font(.scale(.caption))
                    .kitButton(.icon(), tokens)
                    .accessibilityLabel(Text(verbatim: "Reset \(control.label)"))
                    .help("Reset")
            }
        }
        .frame(width: PanelGrid.reset)
    }
}

/// One panel section: a header that opens and closes it, its front controls, then "More" in place (S10 §2.2).
/// Rows keep the section's own inset, so "More" rows line up with the front rows and get the same slider width.
struct SectionView: View {
    @Bindable var model: EditModel
    let section: PanelSection
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    /// The stop of a section's "More".
    static let more = "more"

    private var expanded: Bool { model.openSections.contains(section.id) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSectionHeader(title: section.label, open: model.open(section.id), tokens: tokens) {
                if expanded { buttons.transition(policy.fade) }
            }
            .foldKeys(model.open(section.id))
            .panelStop(nil)
            if expanded {
                VStack(alignment: .leading, spacing: 0) {
                    rows(model.controls(section, \.front))
                    if section.id == "light" { subjectLightRow }
                    // The core leaves "More" empty unless it hides two or more controls behind a front one (S10-A20).
                    let more = model.controls(section, \.more)
                    if !more.isEmpty {
                        moreButton
                        if model.moreOpen.contains(section.id) {
                            VStack(alignment: .leading, spacing: 0) { rows(more) }.transition(policy.fade)
                        }
                    }
                }
                .padding(.bottom, Scale.Space.s)
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .environment(\.panelSection, section.id)
        .task(id: model.reveal) {  // "Go to" a control of this section: open it and its "More"
            guard let id = model.reveal, section.controls.contains(where: { $0.id == id }) else { return }
            model.openSections.insert(section.id)
            if model.controls(section, \.more).contains(where: { $0.id == id }) { model.moreOpen.insert(section.id) }
        }
    }

    /// The header's small buttons: Auto where the section has one, then Reset.
    @ViewBuilder private var buttons: some View {
        if let auto = section.controls.first(where: { $0.kind == .auto }) {
            Button { model.autoLight() } label: { Text(verbatim: auto.label) }
                .kitButton(.chip(on: false), tokens, busy: model.autoEditing == .light)
                .help("Auto light adjustments")
        }
        if section.id == "detail" {
            Button("Auto") { model.autoNoise() }
                .kitButton(.chip(on: false), tokens, busy: model.autoEditing == .noise)
                .help("Auto noise reduction")
                .accessibilityLabel("Auto noise reduction")
        }
        Button("Reset") { model.resetSection(section.id) }
            .kitButton(.chip(on: false), tokens)
            .help(Text(verbatim: "Reset \(section.label)"))
            .accessibilityLabel(Text(verbatim: "Reset \(section.label)"))
    }

    private var moreButton: some View {
        let open = Binding(
            get: { model.moreOpen.contains(section.id) },
            set: { if $0 { model.moreOpen.insert(section.id) } else { model.moreOpen.remove(section.id) } })
        return Button {
            policy.easeIfClicked(open.wrappedValue ? .exit : .standard) { open.wrappedValue.toggle() }
        } label: {
            HStack(spacing: Scale.Space.xs) {
                Text("More")
                Image(systemName: "chevron.right").font(.scale(.caption)).fontWeight(.semibold)
                    .rotationEffect(.degrees(open.wrappedValue ? 90 : 0))
                Spacer()
            }
            .foregroundStyle(tokens(.muted))
            .frame(height: PanelGrid.rowHeight)
            .contentShape(.rect)
        }
        .ringButton(tokens)
        .accessibilityValue(open.wrappedValue ? "expanded" : "collapsed")
        .panelStop(Self.more, ring: tokens)
        .foldKeys(open)
    }

    /// Subject light slider when the subject model is installed, else a line that says why it is not there.
    @ViewBuilder private var subjectLightRow: some View {
        if model.subjectModelAvailable {
            let control = EditModel.subjectLightControl
            HelpColumn(model: model, control: nil, tokens: tokens, inline: true) {
                SliderRow(model: model, control: control, tokens: tokens, value: model.value(control)).equatable()
            }
            .contextMenu { Button("Reset") { if model.disabled == nil { model.reset(control) } } }
        } else {
            Text("Subject light is not available: its subject model is not installed.")
                .font(.scale(.caption))
                .foregroundStyle(tokens(.muted))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, Scale.Space.xs)
        }
    }

    /// Rotate, Crop and Straighten live in the Crop & rotate tool rather than the Fine-tune panel; Auto is a button in its
    /// section's header.
    static func isHiddenInPanel(_ control: PanelControl) -> Bool {
        switch control.kind {
        case .rotate, .crop, .auto, .retouch: true
        default: control.id == "geometry.straighten"
        }
    }

    static func hasVisibleControls(_ section: PanelSection) -> Bool {
        section.controls.contains { !isHiddenInPanel($0) }
    }

    /// The rows, with a control's `group` heading ("Sharpening") above the first of a run that shares it.
    @ViewBuilder private func rows(_ list: [PanelControl]) -> some View {
        ForEach(Array(list.enumerated()), id: \.element.id) { i, control in
            if let group = control.group, i == 0 || list[i - 1].group != group {
                PanelSubheader(title: group, tokens: tokens)
            }
            PanelControlRow(model: model, control: control, tokens: tokens)
        }
    }
}

/// A slider in the panel's grid, with its value as text (S14 §2.13 item 6, S10 §2.2). Its keys are `PanelKey`'s: arrows
/// step, committing 600 ms after the last; Return types a value; Backspace, 0 or a double-click resets. The value is also
/// a button that opens the field, which commits on Return and reverts on Esc or when focus leaves.
struct SliderRow: View, Equatable {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    /// The document's value, read by the parent, so this row does not depend on the whole document.
    let value: Double
    /// The value is shown as a percent of 1 ("100 %"), for Strength.
    var percent = false
    /// Learning mode shows a "?" beside the name.
    var explain = false
    /// A fine-tune field's total text, tick, spoken value and lock, read by the parent; nil for any other slider.
    var fine: EditModel.FineRead? = nil
    @State private var typing = false
    @State private var typed = ""
    /// Counts double-click resets: the knob glides back for those, and for nothing else.
    @State private var resets = 0
    @FocusState private var fieldFocused: Bool
    @Environment(\.panelFocus) private var focus
    @Environment(\.panelSection) private var section

    nonisolated static func == (a: SliderRow, b: SliderRow) -> Bool {
        // The theme too: a switch of theme, or the palette arriving at start-up, must redraw the row.
        a.control == b.control && a.value == b.value && a.percent == b.percent && a.fine == b.fine && a.explain == b.explain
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

    private func type(_ text: String) {
        typed = text
        typing = true
    }

    /// One of the two small arrows beside the value: one step a click (⇧ ten, ⌥ a tenth), repeating while held. The
    /// slider itself is what VoiceOver adjusts, so the arrows are hidden from it.
    private func stepArrow(_ symbol: String, _ direction: Double) -> some View {
        Button {
            let keys = NSEvent.modifierFlags
            let size = keys.contains(.shift) ? 10 : keys.contains(.option) ? 0.1 : 1
            write { model.nudge(control, steps: direction * size) }
        } label: {
            Image(systemName: symbol).font(.scale(.caption)).imageScale(.small).fontWeight(.semibold)
                .foregroundStyle(tokens(.muted))
                .frame(width: PanelGrid.reset, height: PanelGrid.rowHeight / 2)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .buttonRepeatBehavior(.enabled)
        .help(Text(verbatim: "One step \(direction > 0 ? "up" : "down") · ⇧ ten steps · ⌥ a tenth"))
        .accessibilityHidden(true)
    }

    /// Return and Esc give the focus back to the slider.
    private func stopTyping() {
        typing = false
        focus?.wrappedValue = PanelStop(section: section, control: control.id)
    }

    @ViewBuilder private func valueAndArrows(text: String, full: String, differs: Bool) -> some View {
            Group {
                if typing {
                    TextField(text: $typed) { Text(verbatim: control.label) }
                        .labelsHidden()
                        .textFieldStyle(.plain)
                        .multilineTextAlignment(.trailing)
                        .focused($fieldFocused)
                        .onAppear { fieldFocused = true }
                        .onSubmit {
                            if let number = SliderText.number(typed) {
                                write { model.enter(control, percent ? number / 100 : number) }
                            }
                            stopTyping()
                        }
                        .onExitCommand { stopTyping() }
                        .onDisappear { model.fieldEditing = false }
                        .onChange(of: fieldFocused) { _, focused in
                            if !focused { typing = false }
                        }
                        .frame(width: PanelGrid.value, height: UIPolicy.minimumTarget)
                        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
                } else {
                    Button { type(full) } label: {
                        Text(verbatim: text).lineLimit(1)
                            .foregroundStyle(tokens(differs ? .text : .muted))
                            .frame(width: PanelGrid.value, height: UIPolicy.minimumTarget, alignment: .trailing)
                    }
                    .ringButton(tokens)
                    .accessibilityLabel(Text(verbatim: "Type a value for \(control.label)"))
                }
            }
            .monospacedDigit()
            VStack(spacing: 0) {
                stepArrow("chevron.up", 1)
                stepArrow("chevron.down", -1)
            }
    }

    var body: some View {
        if case .slider(let d, let hi, let lo, let step) = control.kind {
            // Strength is 0 to 1.5 in the document, and read and typed in percent.
            let (total, shownStep) = percent ? (value * 100, 1) : (fine?.total ?? value, step)
            let text = SliderText.format(total, step: shownStep) + (percent ? " %" : "")
            let full = SliderText.full(total, step: shownStep)
            let locked = fine?.locked == true
            let differs = fine.map { $0.own.map { abs($0) > 1e-9 } ?? false } ?? (abs(value - (d ?? 0)) > 1e-9)
            PanelRow(
                control: control, tokens: tokens, stacked: true, locked: locked, changed: differs,
                reset: { write { model.reset(control) } }, glide: glideBack,
                beside: explain && model.learningMode
                    ? AnyView(ExplainButton(model: model, control: control, tokens: tokens)) : nil,
                trailing: AnyView(valueAndArrows(text: text, full: full, differs: differs))
            ) {
                KitSlider(
                    value: value, range: lo...hi, label: control.label, origin: lo < 0 ? d : nil, tick: fine?.tick,
                    tokens: tokens,
                    set: { next in
                        write { model.change(control, to: next, fine: NSEvent.modifierFlags.contains(.option)) }
                    },
                    onEditingChanged: model.gesture
                )
                .motion(.move, value: resets)
                .accessibilityValue(Text(verbatim: fine?.a11y ?? text))
                // VoiceOver's own increment is not the panel step: adjust by one step.
                .accessibilityAdjustableAction { dir in
                    write { model.nudge(control, steps: dir == .increment ? 1 : -1) }
                }
                .simultaneousGesture(TapGesture(count: 2).onEnded { glideBack() })
                .panelStop(control.id)
                .onPanelKey { key in
                    switch key {
                    case .step(let steps): write { model.nudge(control, steps: steps) }
                    case .enter: type(full)
                    case .reset: write { model.reset(control) }
                    default: return false
                    }
                    return true
                }
            }
            .disabled(locked)
            .onChange(of: typing) { _, now in model.fieldEditing = now }
        }
    }
}

/// The histogram's own view, so a reply that sets it does not re-run `PanelView`.
struct HistogramBox: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View { HistogramView(histogram: model.histogram, tokens: tokens) }
}

/// Over the action bar: the running paste, apply or Auto batch with Cancel (Tauri `TopBar.tsx`), then the last batch's
/// line with Undo and its skipped photos (Tauri `ActionBar.tsx`). Not animated: a key can start a batch (⌘V).
struct BatchLine: View {
    let app: AppModel
    let tokens: Tokens
    @State private var details = false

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
            // A finished batch with nothing skipped is a toast (`runBatch`); the line stays for one that is running,
            // failed, or has skipped photos to show.
            let note = app.editBatch.flatMap { $0.report.map { !$0.skipped.isEmpty } ?? ($0.kind == .error) ? $0 : nil }
            if running != nil || note != nil {
                Group {
                    if let running, let text = label(running) {
                        JobChip(label: text, progress: running, tokens: tokens) { app.cancel(running.job) }
                    } else if let note {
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
            }
        }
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
            HStack(spacing: Scale.Space.s) {
                Text("Clipping").fixedSize().accessibilityHidden(true)
                Spacer(minLength: 0)
                Toggle("Highlights", isOn: $model.clipHighlights)
                    .fixedSize()
                    .accessibilityLabel("Highlight clipping")
                    .help("Highlight clipping (J)")
                Toggle("Shadows", isOn: $model.clipShadows)
                    .fixedSize()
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

    var body: some View {
        let app = model.app
        let image = app.thumbs[item.key]
        let failed = app.failedThumbs.contains(item.key)
        let current = model.current?.key == item.key
        let selected = app.selection.contains(item.key)
        let versions = VersionTabs.badge(item.versions)
        Button(action: pick) {
            FadeImage(
                image: image ?? app.lastThumbs[item.key], failed: failed,
                contentMode: .fill, cornerRadius: Scale.Radius.medium, tokens: tokens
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
            .overlay(alignment: .bottomLeading) {
                if let versions {
                    HintChip("\(versions)", symbol: "square.on.square", tokens).padding(Scale.Space.xs / 2)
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
        .accessibilityLabel(Text(verbatim: item.name + (versions.map { ", \($0) versions" } ?? "") + (item.offline ? ", offline" : "")))
        .accessibilityAddTraits(selected ? .isSelected : [])
        // Asks again when the key changes (the photo was read), an edit dropped the image, or a failure was cleared.
        .task(id: image == nil && !failed ? item.key : nil) { await app.thumbnail(item) }
    }
}
