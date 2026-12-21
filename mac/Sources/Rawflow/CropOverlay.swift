// SPDX-License-Identifier: GPL-3.0-or-later
// The Crop & rotate tool: the crop frame with its grid and handles over the photo, the straighten ruler, and the right
// panel's controls while cropping (`CropPanel`: aspect, rotate, transform, the guide, Reset all / Cancel / Done).
// Layout, drawing and input only: crop math is the core's (`edit_crop_*`), geometry values write by S01 path.
import AppKit
import RawflowKit
import enum RawflowProtocol.CropHandle
import struct RawflowProtocol.CropFrame
import struct RawflowProtocol.CropRatio
import SwiftUI

/// Everything over the fitted frame (`size`) while Crop & rotate is on: the area outside the kept frame faded, the
/// rule-of-thirds grid on the kept frame, and the crop frame with its handles. `space` is the core's crop space.
struct CropLayer: View {
    @Bindable var model: EditModel
    let space: CropFrame
    let size: CGSize
    let tokens: Tokens

    var body: some View {
        let photo = CropLayout.photo(inscribed: space.inscribed, in: size)
        let kept = CropLayout.kept(crop: model.cropDraft, in: photo)
        ZStack(alignment: .topLeading) {
            Path { p in
                p.addRect(CGRect(origin: .zero, size: size))
                p.addRect(kept)
            }
            .fill(tokens(.photoSurround).opacity(0.7), style: FillStyle(eoFill: true))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            LevelGrid(size: kept.size, fine: model.straightening).offset(x: kept.minX, y: kept.minY)
            CropOverlay(model: model, photo: photo, size: size, tokens: tokens)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }
}

/// The frame over the fitted photo (`photo`, in the fitted frame of `size`): an accent border and 10 % fill, four edge
/// bars and four corner marks, and Confirm / Cancel in `CropBar`. A pointer drag on the frame moves it, on an edge or a
/// corner resizes it; arrow keys on the frame move it (⇧ for larger steps) and on a handle resize it; Enter confirms
/// and Esc cancels.
struct CropOverlay: View {
    @Bindable var model: EditModel
    let photo: CGRect
    let size: CGSize
    let tokens: Tokens
    @FocusState private var focus: Part?
    /// The frame as it was when the drag began: every request carries the whole drag so far from it.
    @State private var from: [Double]?

    enum Part: Hashable { case frame, handle(CropHandle) }

    /// One arrow press: 1 % of the picture, 5 % with ⇧ (Tauri `CROP_STEP`, `CROP_BIG`).
    private static let step = 0.01
    private static let bigStep = 0.05
    /// A corner's hit square, an edge's hit thickness, and how far a hit area reaches outside the frame.
    private static let corner: CGFloat = 24
    private static let thick: CGFloat = 16
    private static let outside: CGFloat = 4

    private static let handles: [(CropHandle, String)] = [
        (.cropHandleLeft, "Crop left edge"), (.cropHandleRight, "Crop right edge"), (.top, "Crop top edge"),
        (.bottom, "Crop bottom edge"), (.topLeft, "Crop top left corner"), (.topRight, "Crop top right corner"),
        (.bottomLeft, "Crop bottom left corner"), (.bottomRight, "Crop bottom right corner"),
    ]

    var body: some View {
        let r = model.cropDraft
        let kept = CropLayout.kept(crop: r, in: photo)
        let (pw, ph) = (Int((r[2] * 100).rounded()), Int((r[3] * 100).rounded()))
        let label =
            "Crop area, \(pw) by \(ph) percent. Arrow keys move it, Shift for larger steps, Enter confirms, Esc cancels."
        ZStack(alignment: .topLeading) {
            Rectangle().fill(tokens(.accent).opacity(0.1))
                .overlay { Rectangle().strokeBorder(tokens(.accent), lineWidth: 2) }
                .overlay { FocusRingShape(on: focus == .frame, tokens: tokens, cornerRadius: .zero) }
                .frame(width: kept.width, height: kept.height)
                .contentShape(.rect)
                .pointerStyle(from == nil ? .grabIdle : .grabActive)
                .focusable()
                .focused($focus, equals: .frame)
                .focusEffectDisabled()
                .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow]) { key(.move, $0) }
                .onKeyPress(keys: [.return, .escape]) { model.app.key($0, focus: .canvas) }
                .gesture(drag(.move))
                .accessibilityElement()
                .accessibilityLabel(Text(verbatim: label))
                .help("Drag to move · arrow keys move, ⇧ larger steps · Enter confirms, Esc cancels")
                .position(x: kept.midX, y: kept.midY)
            // Edges, then corners above them where the two meet.
            ForEach(Self.handles, id: \.0) { handle($0.0, $0.1, kept: kept) }
            // While a free drag is near a menu ratio (the core snaps to it), its name sits at the top of the frame.
            if from != nil, !model.locked, let id = model.matchedRatio,
                let ratio = model.ratios.first(where: { $0.id == id })
            {
                HintChip("≈ \(ratio.label)", tokens)
                    .position(x: kept.midX, y: kept.minY + Scale.Space.l)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .coordinateSpace(.named("crop"))
        .onAppear { focus = .frame }
    }

    /// One handle: a hit area reaching a little outside the frame, with its mark inside the frame (so a full frame is
    /// not cut at the photo's edge). Focusable; its arrows resize, not move the frame.
    private func handle(_ h: CropHandle, _ label: String, kept k: CGRect) -> some View {
        let (hit, align, inset) = Self.place(h, k)
        return ZStack(alignment: align) {
            Color.clear
            mark(h).padding(inset, Self.outside + 1)
                .overlay { FocusRingShape(on: focus == .handle(h), tokens: tokens, cornerRadius: .zero) }
        }
        .frame(width: hit.width, height: hit.height)
        .contentShape(.rect)
        .pointerStyle(Self.pointer(h))
        .gesture(drag(h))
        .focusable()
        .focused($focus, equals: .handle(h))
        .focusEffectDisabled()
        .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow]) { key(h, $0) }
        .accessibilityElement()
        .accessibilityLabel(Text(verbatim: label))
        .position(x: hit.midX, y: hit.midY)
    }

    /// The visible mark: a short bar on an edge, an L on a corner.
    @ViewBuilder private func mark(_ h: CropHandle) -> some View {
        switch h {
        case .cropHandleLeft, .cropHandleRight:
            Rectangle().fill(tokens(.text)).frame(width: 4, height: 24)
        case .top, .bottom:
            Rectangle().fill(tokens(.text)).frame(width: 24, height: 4)
        default:
            CornerMark(right: h == .topRight || h == .bottomRight, bottom: h == .bottomLeft || h == .bottomRight)
                .stroke(tokens(.text), lineWidth: 3)
                .frame(width: 18, height: 18)
        }
    }

    /// A handle's hit rect on the kept frame `k`, where its mark sits in it, and which sides of the mark face outward.
    private static func place(_ h: CropHandle, _ k: CGRect) -> (CGRect, Alignment, Edge.Set) {
        let (c, t, o) = (min(corner, k.width / 2, k.height / 2), thick, outside)
        let (alongX, alongY) = (max(k.width - 2 * c, 0), max(k.height - 2 * c, 0))
        switch h {
        case .cropHandleLeft: return (CGRect(x: k.minX - o, y: k.minY + c, width: t, height: alongY), .leading, .leading)
        case .cropHandleRight:
            return (CGRect(x: k.maxX - t + o, y: k.minY + c, width: t, height: alongY), .trailing, .trailing)
        case .top: return (CGRect(x: k.minX + c, y: k.minY - o, width: alongX, height: t), .top, .top)
        case .bottom: return (CGRect(x: k.minX + c, y: k.maxY - t + o, width: alongX, height: t), .bottom, .bottom)
        case .topLeft: return (CGRect(x: k.minX - o, y: k.minY - o, width: corner, height: corner), .topLeading, [.top, .leading])
        case .topRight:
            return (CGRect(x: k.maxX - corner + o, y: k.minY - o, width: corner, height: corner), .topTrailing, [.top, .trailing])
        case .bottomLeft:
            return (CGRect(x: k.minX - o, y: k.maxY - corner + o, width: corner, height: corner), .bottomLeading, [.bottom, .leading])
        case .bottomRight:
            return (
                CGRect(x: k.maxX - corner + o, y: k.maxY - corner + o, width: corner, height: corner), .bottomTrailing,
                [.bottom, .trailing]
            )
        case .move: return (k, .center, [])
        }
    }

    private static func pointer(_ h: CropHandle) -> PointerStyle {
        switch h {
        case .cropHandleLeft: .frameResize(position: .leading)
        case .cropHandleRight: .frameResize(position: .trailing)
        case .top: .frameResize(position: .top)
        case .bottom: .frameResize(position: .bottom)
        case .topLeft: .frameResize(position: .topLeading)
        case .topRight: .frameResize(position: .topTrailing)
        case .bottomLeft: .frameResize(position: .bottomLeading)
        case .bottomRight: .frameResize(position: .bottomTrailing)
        case .move: .default
        }
    }

    /// A drag on `handle`: each change asks the core for the frame `start` moved by the whole drag so far. The drag is
    /// measured in the fixed `crop` space, and `photo` turns points into the core's crop fractions.
    private func drag(_ handle: CropHandle) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .named("crop"))
            .onChanged { drag in
                let start = from ?? model.cropDraft
                from = start
                guard photo.width > 0, photo.height > 0, drag.translation != .zero else { return }
                model.cropNudge(
                    handle, dx: drag.translation.width / photo.width, dy: drag.translation.height / photo.height,
                    from: start)
            }
            .onEnded { _ in from = nil }
    }

    private func key(_ handle: CropHandle, _ press: KeyPress) -> KeyPress.Result {
        let by = press.modifiers.contains(.shift) ? Self.bigStep : Self.step
        switch press.key {
        case .leftArrow: model.cropNudge(handle, dx: -by, dy: 0)
        case .rightArrow: model.cropNudge(handle, dx: by, dy: 0)
        case .upArrow: model.cropNudge(handle, dx: 0, dy: -by)
        default: model.cropNudge(handle, dx: 0, dy: by)
        }
        return .handled
    }
}

/// An L in the corner of its rect, both arms along the rect's sides.
private struct CornerMark: Shape {
    let right: Bool
    let bottom: Bool

    func path(in rect: CGRect) -> Path {
        let r = rect.insetBy(dx: 1.5, dy: 1.5)
        let (x, y) = (right ? r.maxX : r.minX, bottom ? r.maxY : r.minY)
        var p = Path()
        p.move(to: CGPoint(x: right ? x - r.width : x + r.width, y: y))
        p.addLine(to: CGPoint(x: x, y: y))
        p.addLine(to: CGPoint(x: x, y: bottom ? y - r.height : y + r.height))
        return p
    }
}

/// Top strip of the Crop & rotate tool: ratio/lock/swap on the left, rotate/flip on the right.
struct CropTopStrip: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let policy: UIPolicy

    /// Locked: the picked ratio. Free: the menu ratio the frame happens to have (`matchedRatio`), else "Free".
    private var ratioLabel: String {
        let id = model.locked ? model.ratioId : model.matchedRatio ?? "free"
        return model.ratios.first { $0.id == id }?.label ?? "Free"
    }

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.xs) {
                Menu {
                    ForEach(model.ratios, id: \.id) { ratio in
                        Button {
                            model.pickRatio(ratio.id)
                        } label: {
                            if ratio.id == model.ratioId {
                                Label { Text(verbatim: ratio.label) } icon: { Image(systemName: "checkmark") }
                            } else {
                                Text(verbatim: ratio.label)
                            }
                        }
                    }
                } label: {
                    Text(verbatim: ratioLabel)
                        .font(.scale(.label))
                        .frame(minWidth: 44, minHeight: 28)
                        .contentShape(.rect)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.visible)
                .fixedSize()
                .padding(.horizontal, Scale.Space.xs)
                .hoverRow(tokens)
                .pointerStyle(.link)
                .disabled(model.ratios.isEmpty)
                .accessibilityLabel(Text(verbatim: "Aspect ratio"))
                .help(Text(verbatim: "Aspect ratio"))
                RailButton(
                    symbol: model.locked ? "lock.fill" : "lock.open", on: model.locked, glass: false, tokens: tokens,
                    help: "Lock aspect ratio"
                ) { model.toggleLock() }
                .accessibilityLabel(Text(verbatim: "Lock aspect ratio"))
                .accessibilityValue(Text(verbatim: model.locked ? "on" : "off"))
                RailButton(
                    symbol: "arrow.left.arrow.right", on: false, glass: false, tokens: tokens, help: "Swap orientation"
                ) { model.swap() }
                .disabled(!model.canSwap)
                .accessibilityLabel(Text(verbatim: "Swap orientation"))
            }
            .padding(.horizontal, Scale.Space.s)
            .padding(.vertical, Scale.Space.xs)
            .glassBar(policy.backdrop(.actionBar), tokens: tokens)
            Spacer()
            HStack(spacing: Scale.Space.xs) {
                turn("rotate.left", "Rotate left", "photo.rotate_left", -1)
                turn("rotate.right", "Rotate right", "photo.rotate_right", 1)
                FlipButtons(model: model, tokens: tokens, glass: false)
            }
            .padding(.horizontal, Scale.Space.s)
            .padding(.vertical, Scale.Space.xs)
            .glassBar(policy.backdrop(.actionBar), tokens: tokens)
        }
    }

    private func turn(_ symbol: String, _ label: String, _ key: String, _ quarterTurns: Int) -> some View {
        RailButton(
            symbol: symbol, on: false, glass: false, tokens: tokens,
            help: EditView.tip(label, key, model.app.router)
        ) { model.rotate(quarterTurns) }
        .accessibilityLabel(label)
        .disabled(model.controlsOff)
    }
}

/// Right-side perspective sliders inside the Crop & rotate tool: Vertical and Horizontal (-100..100).
struct TransformSlidersPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            SectionLabel("Transform", tokens)
            PerspectiveSliderRow(model: model, control: .vertical, tokens: tokens)
            PerspectiveSliderRow(model: model, control: .horizontal, tokens: tokens)
        }
        .font(.scale(.label))
        .padding(Scale.Space.m)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.medium))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        .frame(maxHeight: .infinity, alignment: .center)
    }
}

private struct PerspectiveSliderRow: View {
    @Bindable var model: EditModel
    let control: GeometryControl
    let tokens: Tokens
    @State private var typing = false

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.xs) {
                Text(verbatim: control.label).foregroundStyle(tokens(.muted))
                Spacer()
                ValueField(model: model, control: control, typing: $typing, tokens: tokens)
                ResetButton(model: model, control: control, tokens: tokens)
            }
            GeometrySlider(model: model, control: control, typing: $typing, tokens: tokens)
        }
    }
}

/// One numeric `geometry` field: its range, its step, and how its value reads.
@MainActor
private struct GeometryControl {
    let path: String
    let label: String
    /// The full name, for VoiceOver and the tooltips of its value and Reset.
    let name: String
    let range: ClosedRange<Double>
    let step: Double
    /// With a unit the value also shows its sign.
    var unit = ""
    let help: String
    /// The guide's sentence, and where a move to the right takes the corners of `CropGuide.before`.
    let sentence: String
    let after: [CGPoint]

    static let straighten = GeometryControl(
        path: "geometry.straighten", label: "Straighten", name: "straighten angle", range: -45...45, step: 0.1,
        unit: "°",
        help: "Straighten (-45° to +45°) · arrows 0.1°, ⇧ 1°, ⌘ 0.01° · Return types a value · double-click resets",
        sentence: "Levels a tilted horizon; right turns the photo anticlockwise.",
        after: [
            CGPoint(x: 8.2, y: 11.3), CGPoint(x: 43.6, y: 5.1), CGPoint(x: 47.8, y: 28.7), CGPoint(x: 12.4, y: 34.9),
        ])
    static let vertical = GeometryControl(
        path: "geometry.vertical", label: "Vertical", name: "vertical perspective", range: -100...100, step: 1,
        help: "Vertical perspective (-100 to 100) · arrows 1, ⇧ 10, ⌘ 0.1 · Return types a value · double-click resets",
        sentence: "Stands up a building that leans back; right widens the top of the photo.",
        after: [CGPoint(x: 4, y: 8), CGPoint(x: 52, y: 8), CGPoint(x: 40, y: 32), CGPoint(x: 16, y: 32)])
    static let horizontal = GeometryControl(
        path: "geometry.horizontal", label: "Horizontal", name: "horizontal perspective", range: -100...100, step: 1,
        help: "Horizontal perspective (-100 to 100) · arrows 1, ⇧ 10, ⌘ 0.1 · Return types a value · double-click resets",
        sentence: "Evens out a wall shot from the side; right makes the left edge taller.",
        after: [CGPoint(x: 10, y: 3), CGPoint(x: 46, y: 13), CGPoint(x: 46, y: 27), CGPoint(x: 10, y: 37)])

    /// A tenth of a step: ⌘ arrows, an Option-drag and typed values.
    var fineStep: Double { step / 10 }

    func value(_ model: EditModel) -> Double { model.geometryValue(path) }

    /// The number alone, with one more decimal when it is off the step's grid: what the value field starts with.
    func number(_ value: Double) -> String { String(format: "%.\(places(value))f", value) }

    func text(_ value: Double) -> String {
        (unit.isEmpty || value == 0 ? number(value) : String(format: "%+.\(places(value))f", value)) + unit
    }

    private func places(_ value: Double) -> Int {
        let steps = value / step
        return (step < 1 ? 1 : 0) + (abs(steps - steps.rounded()) > 1e-3 ? 1 : 0)
    }

    func set(_ model: EditModel, to value: Double, step: Double) {
        model.setGeometry(path, to: value, lo: range.lowerBound, hi: range.upperBound, step: step)
    }

    func nudge(_ model: EditModel, steps: Int, step: Double) {
        model.nudgeGeometry(path, steps: steps, lo: range.lowerBound, hi: range.upperBound, step: step)
    }

    func type(_ model: EditModel, _ text: String) {
        model.typeGeometry(path, text, lo: range.lowerBound, hi: range.upperBound, step: fineStep)
    }

    static let keys: Set<KeyEquivalent> = [.leftArrow, .rightArrow, .delete, "0"]

    /// The slider keys of `design/BRAND.md`: ← → one step, ⇧ ten, ⌘ a tenth; Backspace or 0 resets.
    func key(_ model: EditModel, _ press: KeyPress) -> KeyPress.Result {
        let fine = press.modifiers.contains(.command)
        guard !press.modifiers.contains(.option) else { return .ignored }
        switch press.key {
        case .leftArrow, .rightArrow:
            let by = !fine && press.modifiers.contains(.shift) ? 10 : 1
            nudge(model, steps: press.key == .leftArrow ? -by : by, step: fine ? fineStep : step)
        default:
            if fine { return .ignored }
            model.resetGeometry(path)
        }
        return .handled
    }
}

/// The kit slider on a geometry field, with the slider keys; Return opens the row's value field (`typing`).
private struct GeometrySlider: View {
    let model: EditModel
    let control: GeometryControl
    @Binding var typing: Bool
    let tokens: Tokens
    /// Counts double-click resets: the knob glides back for those, and for nothing else.
    @State private var resets = 0

    var body: some View {
        let value = control.value(model)
        KitSlider(
            value: value, range: control.range, label: control.name, origin: 0, tokens: tokens,
            set: { next in
                let fine = NSEvent.modifierFlags.contains(.option)
                control.set(model, to: next, step: fine ? control.fineStep : control.step)
            },
            onEditingChanged: { editing in
                moving(editing)
                model.gesture(editing)
            }
        )
        .motion(.move, value: resets)
        .accessibilityValue(Text(verbatim: control.text(value)))
        .accessibilityAdjustableAction { control.nudge(model, steps: $0 == .increment ? 1 : -1, step: control.step) }
        .simultaneousGesture(
            TapGesture(count: 2).onEnded {
                resets += 1
                model.resetGeometry(control.path)
            }
        )
        .onKeyPress(keys: GeometryControl.keys) { control.key(model, $0) }
        .onKeyPress(.return) {
            typing = true
            return .handled
        }
        .help(Text(verbatim: control.help))
    }

    private func moving(_ on: Bool) { model.geometryMoving = on }
}

/// A geometry value as a button; a click (or Return on its slider) turns it into a field of the same size that commits
/// on Enter and reverts on Esc or when focus leaves.
private struct ValueField: View {
    let model: EditModel
    let control: GeometryControl
    @Binding var typing: Bool
    let tokens: Tokens
    /// Enter or Esc ended the typing: the caller may take the focus back.
    var leave: () -> Void = {}
    @State private var typed = ""
    @FocusState private var focused: Bool

    var body: some View {
        let value = control.value(model)
        Group {
            if typing {
                TextField(text: $typed) { Text(verbatim: control.name) }
                    .labelsHidden()
                    .textFieldStyle(.plain)
                    .multilineTextAlignment(.trailing)
                    .focused($focused)
                    .onAppear {
                        typed = control.number(value)
                        focused = true
                    }
                    .onSubmit {
                        control.type(model, typed)
                        end()
                    }
                    .onExitCommand { end() }
                    .onDisappear { model.fieldEditing = false }
                    .onChange(of: focused) { _, now in
                        if !now { typing = false }
                    }
                    .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
            } else {
                Button { typing = true } label: {
                    Text(verbatim: control.text(value))
                        .lineLimit(1)
                        .foregroundStyle(tokens(value == 0 ? .muted : .text))
                        .frame(maxWidth: .infinity, minHeight: UIPolicy.minimumTarget, alignment: .trailing)
                        .contentShape(.rect)
                }
                .ringButton(tokens)
                .accessibilityLabel(Text(verbatim: "Type \(control.name)"))
                .help(Text(verbatim: "Type \(control.name)"))
            }
        }
        .font(.scale(.label))
        .monospacedDigit()
        .frame(width: PanelGrid.value, height: UIPolicy.minimumTarget)
        .onChange(of: typing) { _, now in model.fieldEditing = now }
    }

    private func end() {
        typing = false
        leave()
    }
}

/// Resets a geometry value. Its place is kept while there is nothing to reset.
private struct ResetButton: View {
    let model: EditModel
    let control: GeometryControl
    let tokens: Tokens

    var body: some View {
        let changed = control.value(model) != 0
        Button { model.resetGeometry(control.path) } label: {
            Image(systemName: "arrow.counterclockwise").font(.scale(.caption))
        }
        .kitButton(.icon(), tokens)
        .opacity(changed ? 1 : 0)
        .disabled(!changed)
        .accessibilityLabel(Text(verbatim: "Reset \(control.name)"))
        .help(Text(verbatim: "Reset \(control.name)"))
        .frame(width: PanelGrid.reset)
    }
}

/// Horizontal straighten ruler (-45° to +45°) replacing LevelJoystick: drag to change, tick marks, centre marker,
/// double-click resets, and a clickable numeric readout.
struct StraightenDial: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var dragStart: Double?
    @GestureState private var dragging = false
    @FocusState private var rulerFocused: Bool

    @State private var typing = false

    private let control = GeometryControl.straighten
    private static let inset: CGFloat = 8

    var body: some View {
        let angle = control.value(model)
        HStack(spacing: Scale.Space.s) {
            Text("-45°")
                .font(.scale(.caption))
                .monospacedDigit()
                .foregroundStyle(tokens(.muted))
            GeometryReader { geo in ruler(width: geo.size.width, angle: angle) }
                .frame(height: 30)
                .focusable()
                .focused($rulerFocused)
                .focusEffectDisabled()
                .overlay { FocusRingShape(on: rulerFocused, tokens: tokens) }
                .onTapGesture(count: 2) { model.resetGeometry(control.path) }
                .onKeyPress(keys: GeometryControl.keys) { control.key(model, $0) }
                .onDisappear { endDrag() }
                .accessibilityElement()
                .accessibilityLabel("Straighten")
                .accessibilityValue(Text(verbatim: control.text(angle)))
                .accessibilityAdjustableAction {
                    control.nudge(model, steps: $0 == .increment ? 1 : -1, step: control.step)
                }
                .help("Straighten (-45° to +45°) · drag to adjust · arrows 0.1°, ⇧ 1°, ⌘ 0.01° · double-click resets")
            Text("+45°")
                .font(.scale(.caption))
                .monospacedDigit()
                .foregroundStyle(tokens(.muted))
            ValueField(model: model, control: control, typing: $typing, tokens: tokens)
            ResetButton(model: model, control: control, tokens: tokens)
        }
        .padding(.leading, Scale.Space.m)
        .padding(.trailing, Scale.Space.xs)
        .padding(.vertical, Scale.Space.xs)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.large))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.large).strokeBorder(tokens(.line)) }
    }

    private func ruler(width: CGFloat, angle: Double) -> some View {
        let usable = max(width - 2 * Self.inset, 1)
        return Canvas { ctx, size in
            let baseline = size.height - 9
            let activeLo = min(0, angle)
            let activeHi = max(0, angle)
            for deg in -45...45 {
                let frac = CGFloat(deg + 45) / 90.0
                let x = Self.inset + frac * usable
                let isZero = deg == 0
                let isMajor = deg % 5 == 0
                let h: CGFloat = isZero ? 14 : (isMajor ? 10 : 6)
                let inActive = abs(angle) >= 0.05 && Double(deg) >= activeLo && Double(deg) <= activeHi
                let color: Color =
                    if inActive {
                        tokens(.accent)
                    } else if isZero {
                        tokens(.text)
                    } else if isMajor {
                        tokens(.muted)
                    } else {
                        tokens(.muted).opacity(0.45)
                    }
                var tick = Path()
                tick.move(to: CGPoint(x: x, y: baseline - h))
                tick.addLine(to: CGPoint(x: x, y: baseline))
                ctx.stroke(tick, with: .color(color), lineWidth: isZero ? 1.5 : 1)
            }
            // Pointer triangle `▲` at the current angle (centred at 0° when unstraightened).
            let clamped = min(control.range.upperBound, max(control.range.lowerBound, angle))
            let px = Self.inset + CGFloat((clamped + 45.0) / 90.0) * usable
            var pointer = Path()
            pointer.move(to: CGPoint(x: px, y: baseline + 1))
            pointer.addLine(to: CGPoint(x: px - 4.5, y: baseline + 7.5))
            pointer.addLine(to: CGPoint(x: px + 4.5, y: baseline + 7.5))
            pointer.closeSubpath()
            ctx.fill(pointer, with: .color(abs(angle) >= 0.05 || dragStart != nil ? tokens(.accent) : tokens(.text)))
        }
        .frame(width: width, height: 30)
        .contentShape(.rect)
        .pointerStyle(dragging ? .grabActive : .grabIdle)
        .gesture(
            DragGesture(minimumDistance: 3, coordinateSpace: .local)
                .onChanged { drag in
                    if dragStart == nil {
                        dragStart = control.value(model)
                        rulerFocused = true
                        model.straightening = true
                        model.gesture(true)
                    }
                    let delta = (Double(drag.translation.width) / Double(usable)) * 90.0
                    control.set(model, to: (dragStart ?? 0) + delta, step: control.step)
                }
                .updating($dragging) { _, state, _ in state = true }
                .onEnded { _ in endDrag() }
        )
        .onChange(of: dragging) { _, now in
            if !now { endDrag() }
        }
    }

    private func endDrag() {
        guard dragStart != nil else { return }
        dragStart = nil
        model.straightening = false
        model.gesture(false)
    }
}

/// Bottom Cancel / Done buttons of the Crop & rotate tool.
struct CropBottomButtons: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            Button("Cancel") { model.cancelCrop() }
                .kitButton(.secondary, tokens)
                .help("Cancel (Esc)")
            Button("Done") { model.confirmCrop() }
                .kitButton(.primary, tokens)
                .help("Done (Return)")
        }
        .padding(Scale.Space.xs)
        .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.large))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.large).strokeBorder(tokens(.line)) }
    }
}

/// The crop tool's controls, in the right panel while cropping. It scrolls by itself, over a footer that stays in place.
/// ↑ ↓ move the focus from row to row and ← → along a row of buttons; on a slider ← → change its value.
struct CropPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var guide = false
    /// While Reset all takes back the flips and the turn, one core call after another: what `turned` will be after the
    /// call on its way.
    @State private var resetting: [Double]?
    @FocusState private var focus: CropStop?
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Crop & rotate")
                .font(.scale(.body)).fontWeight(.semibold).foregroundStyle(tokens(.text))
                .accessibilityAddTraits(.isHeader)
                .padding(.horizontal, Scale.Space.m)
                .padding(.top, Scale.Space.m)
            ScrollView {
                VStack(alignment: .leading, spacing: Scale.Space.m) {
                    aspect
                    rotate
                    transform
                    guideFold
                }
                .padding(Scale.Space.m)
                .disabled(model.controlsOff)
            }
            .clipped()
            footer
        }
        .font(.scale(.label))
        .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow]) { move($0) }
        .onChange(of: turned) { _, now in
            guard let step = resetting else { return }
            if now == step { resetTurns() } else { resetting = nil }  // anything else is an edit from outside the panel
        }
        // A failed step shows on the banner, and a slider moved off 0 is a new edit: either one ends Reset all.
        .onChange(of: model.banner) { _, now in
            if now != nil { resetting = nil }
        }
        .onChange(of: Self.sliders.contains { $0.value(model) != 0 }) { _, moved in
            if moved { resetting = nil }
        }
    }

    // MARK: Groups

    private var aspect: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            PanelSubheader(title: "Aspect", tokens: tokens) {
                button(.lock, .icon(on: model.locked), "Lock aspect ratio", model.toggleLock) {
                    Image(systemName: model.locked ? "lock.fill" : "lock.open")
                }
                .accessibilityValue(Text(verbatim: model.locked ? "on" : "off"))
                button(.swap, .icon(), "Swap orientation", model.swap) { Image(systemName: "arrow.left.arrow.right") }
                    .disabled(!model.canSwap)
            }
            LazyVGrid(columns: columns, spacing: Scale.Space.xs) {
                ForEach(ratios, id: \.id) { ratio in
                    let on = ratio.id == ratioId
                    button(.ratio(ratio.id), .chip(on: on), "Aspect ratio \(ratio.label)", { model.pickRatio(ratio.id) }) {
                        Text(verbatim: ratio.label).frame(maxWidth: .infinity)
                    }
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
            }
            // The ratios come with the first frame: their two lines are kept until then.
            .frame(minHeight: UIPolicy.minimumTarget * 2 + Scale.Space.xs, alignment: .top)
        }
    }

    private var rotate: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            PanelSubheader(title: "Rotate", tokens: tokens)
            row(.straighten)
            LazyVGrid(columns: columns, spacing: Scale.Space.xs) {
                turn(-1, "rotate.left", "Rotate left", "photo.rotate_left")
                turn(1, "rotate.right", "Rotate right", "photo.rotate_right")
                flip(true, "arrow.left.and.right", "Flip horizontal")
                flip(false, "arrow.up.and.down", "Flip vertical")
            }
        }
    }

    private var transform: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: "Transform", tokens: tokens)
            row(.vertical)
            row(.horizontal)
        }
    }

    private var guideFold: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            PanelSectionHeader(title: "What do these do?", open: $guide, tokens: tokens)
                .focused($focus, equals: .guide)
                .onKeyPress(keys: [.leftArrow, .rightArrow, .space, .return]) { press in
                    switch press.key {
                    case .leftArrow: guide = false
                    case .rightArrow: guide = true
                    default: guide.toggle()
                    }
                    return .handled
                }
            if guide { CropGuide(tokens: tokens).transition(policy.fade) }
        }
    }

    private var footer: some View {
        HStack(spacing: Scale.Space.s) {
            button(.reset, .secondary, "Reset all", help: "Reset the frame, rotation and transform", resetAll) {
                Text("Reset all")
            }
            .disabled(model.controlsOff)
            Spacer(minLength: 0)
            button(.cancel, .secondary, "Cancel", help: "Cancel (Esc)", model.cancelCrop) { Text("Cancel") }
            button(.done, .primary, "Done", help: "Done (Return)", model.confirmCrop) { Text("Done") }
        }
        .padding(Scale.Space.m)
        .overlay(alignment: .top) { Rectangle().fill(tokens(.line)).frame(height: 1).accessibilityHidden(true) }
    }

    // MARK: Pieces

    private let columns = Array(repeating: GridItem(.flexible(), spacing: Scale.Space.xs), count: 4)

    private func row(_ control: GeometryControl) -> some View {
        GeometryRow(model: model, control: control, tokens: tokens, focus: $focus)
    }

    private func turn(_ quarterTurns: Int, _ symbol: String, _ name: String, _ key: String) -> some View {
        button(
            .turn(quarterTurns), .chip(on: false), name, help: EditView.tip(name, key, model.app.router),
            { model.rotate(quarterTurns) }
        ) {
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: symbol)
                Text("90°")
            }
            .frame(maxWidth: .infinity)
        }
    }

    private func flip(_ horizontal: Bool, _ symbol: String, _ name: String) -> some View {
        let on = model.flipped(horizontal ? "geometry.flip_h" : "geometry.flip_v")
        return button(.flip(horizontal), .chip(on: on), name, { model.flip(horizontal: horizontal) }) {
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: symbol)
                Text("Flip")
            }
            .frame(maxWidth: .infinity)
        }
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// A kit button as a stop of the panel. A button takes the focus only with Full Keyboard Access on, so it is made
    /// focusable here, with Space and Return to press it.
    private func button(
        _ stop: CropStop, _ kind: KitButton, _ name: String, help: String? = nil, _ action: @escaping () -> Void,
        @ViewBuilder label: () -> some View
    ) -> some View {
        let radius = if case .chip = kind { Scale.Radius.small } else { Scale.Radius.medium }
        let press = {
            if stop != .reset { resetting = nil }  // another control ends a Reset all that still runs
            action()
        }
        return Button(action: press, label: label)
            .kitButton(kind, tokens)
            .accessibilityLabel(Text(verbatim: name))
            .help(Text(verbatim: help ?? name))
            .focusable()
            .focused($focus, equals: stop)
            .focusEffectDisabled()
            .overlay { FocusRingShape(on: focus == stop, tokens: tokens, cornerRadius: radius) }
            .onKeyPress(keys: [.space, .return]) { _ in
                press()
                return .handled
            }
    }

    // MARK: Ratios

    /// Locked: the picked ratio. Free: the menu ratio the frame happens to have, else Free.
    private var ratioId: String { model.locked ? model.ratioId : model.matchedRatio ?? "free" }

    /// The core's menu with one chip for each shape: of "3:2" and "2:3" the one in use, else the one that lies as the
    /// photo does. Swap gives the other.
    private var ratios: [CropRatio] {
        let wide = (model.shownCrop?.aspect ?? 1) >= 1
        return model.ratios.filter { ratio in
            let sides = ratio.id.split(separator: ":").compactMap { Int($0) }
            guard sides.count == 2, sides[0] != sides[1] else { return true }
            if ratio.id == ratioId { return true }
            return "\(sides[1]):\(sides[0])" != ratioId && (sides[0] > sides[1]) == wide
        }
    }

    // MARK: Focus

    /// The stops, a line for each row of the panel.
    private var stops: [[CropStop]] {
        [
            model.canSwap ? [.lock, .swap] : [.lock], ratios.map { .ratio($0.id) },
            [.slider(GeometryControl.straighten.path)], [.turn(-1), .turn(1), .flip(true), .flip(false)],
            [.slider(GeometryControl.vertical.path)], [.slider(GeometryControl.horizontal.path)], [.guide],
            [.reset, .cancel, .done],
        ].filter { !$0.isEmpty }
    }

    private func move(_ press: KeyPress) -> KeyPress.Result {
        let stops = stops
        guard press.modifiers.isDisjoint(with: [.command, .option, .shift]), let focus,
            let row = stops.firstIndex(where: { $0.contains(focus) }), let at = stops[row].firstIndex(of: focus)
        else { return .ignored }
        let by = press.key == .downArrow || press.key == .rightArrow ? 1 : -1
        if press.key == .upArrow || press.key == .downArrow {
            guard stops.indices.contains(row + by) else { return .handled }
            // A row is entered at the ratio in use or at Done, else at its first control.
            let next = stops[row + by]
            self.focus = next.first { $0 == .ratio(ratioId) || $0 == .done } ?? next.first
        } else if stops[row].count == 1 {
            return .ignored  // a slider or the fold has its own ← →
        } else if stops[row].indices.contains(at + by) {
            self.focus = stops[row][at + by]
        }
        return .handled
    }

    // MARK: Reset all

    /// The turn and the flips in the document: each step of Reset all waits for the last one to show here.
    private var turned: [Double] {
        [
            model.geometryValue("geometry.rotate"), model.flipped("geometry.flip_h") ? 1 : 0,
            model.flipped("geometry.flip_v") ? 1 : 0,
        ]
    }

    private static let sliders = [GeometryControl.straighten, .vertical, .horizontal]

    /// Ignored while it runs: a second flip would put the first one back, and a second turn would add to the first.
    private func resetAll() {
        guard resetting == nil, model.disabled == nil else { return }
        model.banner = nil  // so that a step that fails with the same words still shows as a change
        for control in Self.sliders { model.resetGeometry(control.path) }
        resetTurns()
    }

    /// Undoes one flip or the turn. The frame goes last, because a turn or flip carries it along: Free, and both corners
    /// pushed out as far as the core lets them go.
    private func resetTurns() {
        var left = turned
        guard let step = [1, 2, 0].first(where: { left[$0] != 0 }) else {
            resetting = nil
            model.pickRatio("free")
            model.cropNudge(.topLeft, dx: -1, dy: -1)
            model.cropNudge(.bottomRight, dx: 1, dy: 1)
            return
        }
        let turn = Int(left[0]) / 90
        left[step] = 0
        resetting = left
        if step == 0 { model.rotate(-turn) } else { model.flip(horizontal: step == 1) }
    }
}

/// What can have the focus in `CropPanel`.
private enum CropStop: Hashable {
    case lock, swap, ratio(String), slider(String), turn(Int), flip(Bool), guide, reset, cancel, done
}

/// A slider row of the crop panel on the panel's grid: label, slider, value, reset, and "?" in learning mode.
private struct GeometryRow: View {
    let model: EditModel
    let control: GeometryControl
    let tokens: Tokens
    let focus: FocusState<CropStop?>.Binding
    @State private var typing = false

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            Text(verbatim: control.label)
                .lineLimit(1)
                .foregroundStyle(tokens(.muted))
                .frame(width: PanelGrid.label, alignment: .leading)
                .contentShape(.rect)
                .onTapGesture(count: 2) { model.resetGeometry(control.path) }
                .help(Text(verbatim: control.help))
            GeometrySlider(model: model, control: control, typing: $typing, tokens: tokens)
                .focused(focus, equals: .slider(control.path))
            ValueField(model: model, control: control, typing: $typing, tokens: tokens) {
                focus.wrappedValue = .slider(control.path)
            }
            ResetButton(model: model, control: control, tokens: tokens)
            if model.learningMode {
                Group {
                    // The core explains only the controls of its own panel, so the perspective sliders have no "?".
                    if let explained = model.panel?.sections.flatMap(\.controls).first(where: { $0.id == control.path }) {
                        ExplainButton(model: model, control: explained, tokens: tokens)
                    } else {
                        Color.clear
                    }
                }
                .frame(width: PanelGrid.help)
            }
        }
        .frame(height: PanelGrid.rowHeight)
    }
}

/// "What do these do?": for each slider the photo's outline before (dashed) and after a move to the right, and a sentence.
private struct CropGuide: View {
    let tokens: Tokens
    private static let size = CGSize(width: 56, height: 40)
    static let before = [CGPoint(x: 10, y: 8), CGPoint(x: 46, y: 8), CGPoint(x: 46, y: 32), CGPoint(x: 10, y: 32)]

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            ForEach([GeometryControl.straighten, .vertical, .horizontal], id: \.path) { control in
                HStack(spacing: Scale.Space.m) {
                    ZStack {
                        outline(Self.before).stroke(tokens(.muted), style: StrokeStyle(lineWidth: 1, dash: [3, 2]))
                        outline(control.after).stroke(tokens(.accent), style: StrokeStyle(lineWidth: 2, lineJoin: .round))
                    }
                    .frame(width: Self.size.width, height: Self.size.height)
                    .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(verbatim: control.label).fontWeight(.semibold).foregroundStyle(tokens(.text))
                        Text(verbatim: control.sentence).foregroundStyle(tokens(.muted))
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .accessibilityElement(children: .combine)
            }
        }
    }

    private func outline(_ corners: [CGPoint]) -> Path {
        Path {
            $0.addLines(corners)
            $0.closeSubpath()
        }
    }
}

/// The rule-of-thirds grid over the kept crop frame; shows finer twelfths while dragging the straighten dial.
/// White in both themes, since it lies on the photo and not on the chrome.
struct LevelGrid: View {
    let size: CGSize
    var fine = false
    private let white = Color(.sRGB, red: 1, green: 1, blue: 1)

    var body: some View {
        Canvas { ctx, size in
            let layers: [(Int, Double)] = fine ? [(12, 0.18), (3, 0.55)] : [(3, 0.55)]
            for (parts, opacity) in layers {
                var path = Path()
                for k in 1..<parts {
                    let (x, y) = (size.width * Double(k) / Double(parts), size.height * Double(k) / Double(parts))
                    path.move(to: CGPoint(x: x, y: 0))
                    path.addLine(to: CGPoint(x: x, y: size.height))
                    path.move(to: CGPoint(x: 0, y: y))
                    path.addLine(to: CGPoint(x: size.width, y: y))
                }
                ctx.stroke(path, with: .color(white.opacity(opacity)), lineWidth: 1)
            }
        }
        .frame(width: size.width, height: size.height)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
