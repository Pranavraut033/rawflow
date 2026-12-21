// SPDX-License-Identifier: GPL-3.0-or-later
// The unified Crop & rotate overlay: crop frame with rule-of-thirds, top strip (ratio/lock/swap | rotate/flip),
// right-side perspective sliders (vertical/horizontal), bottom straighten ruler (-45..+45), and Cancel/Done buttons.
// Layout, drawing and input only: crop math is the core's (`edit_crop_*`), geometry values write by S01 path.
import RawflowKit
import enum RawflowProtocol.CropHandle
import struct RawflowProtocol.CropFrame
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
            PerspectiveSliderRow(
                model: model, path: "geometry.vertical", label: "Vertical",
                help: "Vertical perspective (-100 to 100) · double-click resets", tokens: tokens)
            PerspectiveSliderRow(
                model: model, path: "geometry.horizontal", label: "Horizontal",
                help: "Horizontal perspective (-100 to 100) · double-click resets", tokens: tokens)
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
    let path: String
    let label: String
    let help: String
    let tokens: Tokens
    @State private var live: Double?
    @State private var gesturing = false

    private static let lo = -100.0
    private static let hi = 100.0
    private static let step = 1.0

    var body: some View {
        let value = model.geometryValue(path)
        let text = EditModel.format(value, step: Self.step)
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.xs) {
                Text(verbatim: label)
                    .foregroundStyle(tokens(.muted))
                    .padding(.horizontal, Scale.Space.xs)
                    .hoverRow(tokens, cornerRadius: Scale.Radius.small)
                    .pointerStyle(.link)
                    .onTapGesture(count: 2) { model.resetGeometry(path) }
                    .help(Text(verbatim: help))
                    .padding(.leading, -Scale.Space.xs)  // the text stays in line with the slider
                Spacer()
                ValueField(
                    model: model, path: path, name: "\(label.lowercased()) perspective", readout: text, seed: text,
                    range: Self.lo...Self.hi, step: Self.step, tokens: tokens)
                ResetButton(
                    model: model, path: path, name: "\(label.lowercased()) perspective",
                    changed: abs(value) >= Self.step / 2, tokens: tokens)
            }
            Ringed(tokens: tokens) {
                Slider(
                    value: Binding(
                        get: { live ?? value },
                        set: {
                            if gesturing { live = $0 }
                            model.setGeometry(path, to: $0, lo: Self.lo, hi: Self.hi, step: Self.step)
                        }), in: Self.lo...Self.hi
                ) {
                    Text(verbatim: label)
                } onEditingChanged: { editing in
                    gesturing = editing
                    if !editing { live = nil }
                    model.gesture(editing)
                }
                .labelsHidden()
                .accessibilityLabel(Text(verbatim: "\(label) perspective"))
                .accessibilityValue(Text(verbatim: text))
                .accessibilityAdjustableAction { dir in
                    model.nudgeGeometry(path, steps: dir == .increment ? 1 : -1, lo: Self.lo, hi: Self.hi, step: Self.step)
                }
                .simultaneousGesture(TapGesture(count: 2).onEnded { model.resetGeometry(path) })
                .onDisappear {
                    if gesturing {
                        gesturing = false
                        live = nil
                        model.gesture(false)
                    }
                }
                .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .delete]) { press in
                    let by = press.modifiers.contains(.shift) ? 10 : 1
                    switch press.key {
                    case .leftArrow, .downArrow:
                        model.nudgeGeometry(path, steps: -by, lo: Self.lo, hi: Self.hi, step: Self.step)
                    case .rightArrow, .upArrow:
                        model.nudgeGeometry(path, steps: by, lo: Self.lo, hi: Self.hi, step: Self.step)
                    default:
                        model.resetGeometry(path)
                    }
                    return .handled
                }
                .help(Text(verbatim: help))
            }
        }
    }
}

/// A geometry value as a button; a click turns it into a field of the same size that commits on Enter and reverts on
/// Esc or when focus leaves.
private struct ValueField: View {
    let model: EditModel
    let path: String
    let name: String
    let readout: String
    /// The text the field starts with.
    let seed: String
    let range: ClosedRange<Double>
    let step: Double
    let tokens: Tokens
    @State private var typing = false
    @State private var typed = ""
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            if typing {
                TextField(text: $typed) { Text(verbatim: name) }
                    .labelsHidden()
                    .textFieldStyle(.plain)
                    .multilineTextAlignment(.trailing)
                    .focused($focused)
                    .onAppear { focused = true }
                    .onSubmit {
                        model.typeGeometry(path, typed, lo: range.lowerBound, hi: range.upperBound, step: step)
                        typing = false
                    }
                    .onExitCommand { typing = false }
                    .onDisappear { model.fieldEditing = false }
                    .onChange(of: focused) { _, now in
                        if !now { typing = false }
                    }
            } else {
                Button {
                    typed = seed
                    typing = true
                } label: {
                    Text(verbatim: readout)
                        .frame(maxWidth: .infinity, minHeight: UIPolicy.minimumTarget, alignment: .trailing)
                        .contentShape(.rect)
                }
                .ringButton(tokens)
                .accessibilityLabel(Text(verbatim: "Type \(name)"))
                .help(Text(verbatim: "Type \(name)"))
            }
        }
        .font(.scale(.label))
        .monospacedDigit()
        .frame(width: PanelView.valueWidth, height: UIPolicy.minimumTarget)
        .onChange(of: typing) { _, now in model.fieldEditing = now }
    }
}

/// Resets a geometry value. Its place is kept while there is nothing to reset.
private struct ResetButton: View {
    let model: EditModel
    let path: String
    let name: String
    let changed: Bool
    let tokens: Tokens

    var body: some View {
        Button { model.resetGeometry(path) } label: {
            Image(systemName: "arrow.counterclockwise").font(.scale(.caption))
        }
        .kitButton(.icon(), tokens)
        .opacity(changed ? 1 : 0)
        .disabled(!changed)
        .accessibilityLabel(Text(verbatim: "Reset \(name)"))
        .help(Text(verbatim: "Reset \(name)"))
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

    private static let path = "geometry.straighten"
    private static let lo = -45.0
    private static let hi = 45.0
    private static let step = 0.1
    private static let inset: CGFloat = 8

    private static func formatAngle(_ v: Double) -> String {
        let clean = abs(v) < 0.05 ? 0.0 : v
        return clean == 0 ? "0.0°" : String(format: "%+.1f°", clean)
    }

    var body: some View {
        let angle = model.geometryValue(Self.path)
        let readout = Self.formatAngle(angle)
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
                .onTapGesture(count: 2) { model.resetGeometry(Self.path) }
                .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .delete]) { press in
                    let by = press.modifiers.contains(.shift) ? 10 : 1
                    switch press.key {
                    case .leftArrow, .downArrow:
                        model.nudgeGeometry(Self.path, steps: -by, lo: Self.lo, hi: Self.hi, step: Self.step)
                    case .rightArrow, .upArrow:
                        model.nudgeGeometry(Self.path, steps: by, lo: Self.lo, hi: Self.hi, step: Self.step)
                    default:
                        model.resetGeometry(Self.path)
                    }
                    return .handled
                }
                .onDisappear { endDrag() }
                .accessibilityElement()
                .accessibilityLabel("Straighten")
                .accessibilityValue(Text(verbatim: readout))
                .accessibilityAdjustableAction { dir in
                    model.nudgeGeometry(
                        Self.path, steps: dir == .increment ? 1 : -1, lo: Self.lo, hi: Self.hi, step: Self.step)
                }
                .help("Straighten (-45° to +45°) · drag to adjust · arrows 0.1°, ⇧ 1° · double-click resets")
            Text("+45°")
                .font(.scale(.caption))
                .monospacedDigit()
                .foregroundStyle(tokens(.muted))
            ValueField(
                model: model, path: Self.path, name: "straighten angle", readout: readout,
                seed: String(format: "%.1f", abs(angle) < 0.05 ? 0.0 : angle), range: Self.lo...Self.hi,
                step: Self.step, tokens: tokens)
            ResetButton(
                model: model, path: Self.path, name: "straighten", changed: abs(angle) >= 0.05, tokens: tokens)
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
            let clamped = min(Self.hi, max(Self.lo, angle))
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
                        dragStart = model.geometryValue(Self.path)
                        rulerFocused = true
                        model.straightening = true
                        model.gesture(true)
                    }
                    let delta = (Double(drag.translation.width) / Double(usable)) * 90.0
                    model.setGeometry(
                        Self.path, to: (dragStart ?? 0) + delta, lo: Self.lo, hi: Self.hi, step: Self.step)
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

/// The crop tool's controls, in the right panel while cropping.
struct CropPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View { EmptyView() }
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
