// SPDX-License-Identifier: GPL-3.0-or-later
// The crop frame over the whole turned picture (Tauri `Crop.tsx`) and the Level grid (Tauri `Canvas.tsx`). Layout,
// drawing and input only: the frame moves by `edit_crop_nudge`, so the core keeps it inside the picture and at its
// minimum size; where the photo sits in the fitted frame is the core's `inscribed` (`CropLayout`).
import RawflowKit
import enum RawflowProtocol.CropHandle
import struct RawflowProtocol.CropFrame
import SwiftUI

/// Everything over the fitted frame (`size`) while Crop or Level is on: the area outside the kept frame faded, the
/// Level grid on the kept frame, and the crop frame with its handles. `space` is the core's crop space of the frame shown.
struct CropLayer: View {
    @Bindable var model: EditModel
    let space: CropFrame
    let size: CGSize
    let tokens: Tokens
    private var straightening: Bool { model.levelling && !model.cropping }

    var body: some View {
        let photo = CropLayout.photo(inscribed: space.inscribed, in: size)
        let kept = CropLayout.kept(crop: model.cropping ? model.cropDraft : model.storedCrop, in: photo)
        ZStack(alignment: .topLeading) {
            Path { p in
                p.addRect(CGRect(origin: .zero, size: size))
                p.addRect(kept)
            }
            .fill(tokens(.photoSurround).opacity(0.7), style: FillStyle(eoFill: true))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            if straightening {
                // What stays in the final picture has an edge; what is cut off is faded, as while cropping.
                Rectangle().strokeBorder(Color(.sRGB, red: 1, green: 1, blue: 1), lineWidth: 1.5)
                    .frame(width: kept.width, height: kept.height)
                    .offset(x: kept.minX, y: kept.minY)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            if model.levelling { LevelGrid(size: kept.size).offset(x: kept.minX, y: kept.minY) }
            if model.cropping { CropOverlay(model: model, photo: photo, size: size, tokens: tokens) }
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
                .overlay { FocusRingShape(on: focus == .frame, tokens: tokens, cornerRadius: 0) }
                .frame(width: kept.width, height: kept.height)
                .contentShape(.rect)
                .pointerStyle(from == nil ? .grabIdle : .grabActive)
                .focusable()
                .focused($focus, equals: .frame)
                .focusEffectDisabled()
                .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow]) { key(.move, $0) }
                .onKeyPress(keys: [.return]) { _ in
                    model.confirmCrop()
                    return .handled
                }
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
                Text(verbatim: "≈ \(ratio.label)")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(tokens(.text))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(tokens(.surface).opacity(0.85), in: .rect(cornerRadius: 4))
                    .position(x: kept.midX, y: kept.minY + 16)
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
                .overlay { FocusRingShape(on: focus == .handle(h), tokens: tokens, cornerRadius: 0) }
        }
        .frame(width: hit.width, height: hit.height)
        .contentShape(.rect)
        .pointerStyle(Self.pointer(h))
        .gesture(drag(h))
        .focusable()
        .focused($focus, equals: .handle(h))
        .focusEffectDisabled()
        // Enter on a handle is not Confirm (only the frame's own Enter is), so it stops here.
        .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .return]) { press in
            press.key == .return ? .handled : key(h, press)
        }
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

/// The crop bar, bottom centre of the canvas where the action bar sits when no crop is on: the ratio menu, Lock and
/// Swap in a glass capsule, then "Confirm crop" and "Cancel crop".
struct CropBar: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let policy: UIPolicy

    /// Locked: the picked ratio. Free: the menu ratio the frame happens to have (`matchedRatio`), else "Free".
    private var ratioLabel: String {
        let id = model.locked ? model.ratioId : model.matchedRatio ?? "free"
        return model.ratios.first { $0.id == id }?.label ?? "Free"
    }

    var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 2) {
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
                        .font(.system(size: 12))
                        .frame(minWidth: 40, minHeight: 26)
                        .contentShape(.rect)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.visible)
                .fixedSize()
                .disabled(model.ratios.isEmpty)
                .accessibilityLabel(Text(verbatim: "Aspect ratio"))
                .help(Text(verbatim: "Aspect ratio of the frame"))
                Button { model.toggleLock() } label: {
                    Image(systemName: model.locked ? "lock.fill" : "lock.open")
                        .frame(width: 26, height: 26)
                        .background(model.locked ? tokens(.accent) : .clear, in: .rect(cornerRadius: 6))
                        .foregroundStyle(model.locked ? tokens(.onAccent) : tokens(.text))
                        .contentShape(.rect)
                }
                .ringButton(tokens, cornerRadius: 6)
                .accessibilityLabel(Text(verbatim: "Lock ratio"))
                .accessibilityValue(Text(verbatim: model.locked ? "on" : "off"))
                .help(Text(verbatim: "Lock the ratio while resizing"))
                Button { model.swap() } label: {
                    Image(systemName: "arrow.left.arrow.right").frame(width: 26, height: 26).contentShape(.rect)
                }
                .ringButton(tokens, cornerRadius: 6)
                .disabled(!model.canSwap)
                .accessibilityLabel(Text(verbatim: "Swap orientation"))
                .help(Text(verbatim: "Swap orientation"))
                turn("rotate.left", "Rotate left", "photo.rotate_left", -1)
                turn("rotate.right", "Rotate right", "photo.rotate_right", 1)
                FlipButtons(model: model, tokens: tokens, glass: false)
            }
            .padding(3)
            .padding(.horizontal, 4)
            .glassBar(policy.backdrop(.actionBar), tokens: tokens)
            Button("Confirm crop") { model.confirmCrop() }
                .buttonStyle(.borderedProminent)
                .tint(tokens(.accent))
                .help("Confirm crop (Enter)")
            Button("Cancel crop") { model.cancelCrop() }
                .help("Cancel crop (Esc)")
        }
        .onKeyPress(.escape) {
            model.cancelCrop()
            return .handled
        }
    }

    private func turn(_ symbol: String, _ label: String, _ key: String, _ quarterTurns: Int) -> some View {
        RailButton(
            symbol: symbol, on: false, glass: false, tokens: tokens,
            help: EditView.tip(label, key, model.app.router)
        ) { model.rotate(quarterTurns) }
        .accessibilityLabel(label)
        .disabled(model.disabled != nil)
    }
}

/// The alignment grid over the fitted photo while Level is open: thirds and twelfths, pointer events pass through.
/// White in both themes, as Tauri draws it, since it lies on the photo and not on the chrome.
struct LevelGrid: View {
    let size: CGSize
    private let white = Color(.sRGB, red: 1, green: 1, blue: 1)

    var body: some View {
        Canvas { ctx, size in
            for (parts, opacity) in [(12, 0.18), (3, 0.55)] {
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
