// SPDX-License-Identifier: GPL-3.0-or-later
// The canvas with its action bar, scroll and key monitor, focus, pick and split overlays, and the batch line.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.FocusMap
import struct RawflowProtocol.JobProgress
import SwiftUI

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

    /// A drag on the photo moves it.
    private var pannable: Bool {
        model.spaceHeld || (model.isZoomedIn && !model.cropping && !model.picking && !model.toolOnCanvas)
    }

    private var desiredHandCursor: HandCursor {
        guard hoveringCanvas, pannable else { return .none }
        return panning ? .closed : .open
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
        .onChange(of: model.toolOnCanvas) { _, _ in syncCursor() }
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
            if model.toolOnCanvas, model.frame != nil {
                if model.masking {
                    MaskOverlay(model: model, tokens: tokens) { focus.wrappedValue = .photo }
                } else {
                    RetouchOverlay(model: model, tokens: tokens) { focus.wrappedValue = .photo }
                }
            }
            // Not under a tool, which has the photo's clicks, nor at Fit without a frame: the canvas may show a button then.
            if pannable || (model.frame != nil && model.canZoom && !model.toolOpen) {
                Color.clear
                    .contentShape(panArea(size), eoFill: true)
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
                            },
                        isEnabled: pannable
                    )
                    // Beside the drag, so neither waits for the other.
                    .simultaneousGesture(
                        SpatialTapGesture(count: 2).onEnded { tap in
                            focus.wrappedValue = .photo
                            model.zoomToggle(px: tap.location.x - size.width / 2, py: tap.location.y - size.height / 2)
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

    /// Where a drag pans and a double-click zooms: the whole canvas but the split's divider, which has its own drag. Space
    /// held pans there too.
    private func panArea(_ size: CGSize) -> Path {
        var area = Path(CGRect(origin: .zero, size: size))
        if model.splitShown, model.beforeFrame != nil, !model.spaceHeld, let frame = model.frame {
            let photo = SplitGeometry.fit(CGSize(width: frame.width, height: frame.height), in: size)
            // Cut to the canvas: what reaches past it would count as inside.
            area.addRect(model.splitGeometry.grip(photo: photo).intersection(CGRect(origin: .zero, size: size)))
        }
        return area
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
                .help(Text(verbatim: "Fit ↔ 100 % (Z, or double-click the photo) · ⌘-scroll or pinch to zoom, drag or scroll to pan"))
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

    /// A 26 × 26 point grip on the divider; the whole strip along the divider takes the drag.
    /// ponytail: the divider has no key of its own (the photo's arrows are photo.prev and photo.next); it moves by
    /// drag and by VoiceOver adjust.
    private func handle(height: CGFloat) -> some View {
        ZStack {
            Rectangle().fill(.clear).frame(width: SplitGeometry.gripWidth, height: height).contentShape(.rect)
            Circle()
                .fill(tokens(.surface))
                .overlay { Circle().strokeBorder(tokens(.text), lineWidth: 1) }
                .overlay {
                    Image(systemName: "arrow.left.and.right").font(.scale(.caption)).fontWeight(.semibold)
                        .foregroundStyle(tokens(.text))
                }
                .frame(width: 26, height: 26)
        }
        .frame(width: SplitGeometry.gripWidth, height: max(26, height))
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
