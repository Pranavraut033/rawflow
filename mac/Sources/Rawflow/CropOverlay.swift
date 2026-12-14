// SPDX-License-Identifier: GPL-3.0-or-later
// The crop frame over the whole picture (Tauri `Crop.tsx`) and the Level grid (Tauri `Canvas.tsx`). Layout, drawing and
// input only: the frame moves by `edit_crop_nudge`, so the core keeps it inside the picture and at its minimum size.
import RawflowKit
import enum RawflowProtocol.CropHandle
import SwiftUI

/// The frame over the fitted photo (`size`): an accent border and 10 % fill, four edge handles, and Confirm / Cancel
/// in `CropBar`. A pointer drag anywhere on it, edges included, moves it; arrow keys on the frame move it (⇧ for
/// larger steps) and on an edge handle resize it; Enter confirms and Esc cancels.
struct CropOverlay: View {
    @Bindable var model: EditModel
    let size: CGSize
    let tokens: Tokens
    @FocusState private var focus: Part?
    /// The frame as it was when the drag began: every request carries the whole drag so far from it.
    @State private var from: [Double]?

    enum Part: Hashable { case frame, edge(CropHandle) }

    /// One arrow press: 1 % of the picture, 5 % with ⇧ (Tauri `CROP_STEP`, `CROP_BIG`).
    private static let step = 0.01
    private static let bigStep = 0.05

    var body: some View {
        let r = model.cropDraft
        let (w, h) = (r[2] * size.width, r[3] * size.height)
        let (pw, ph) = (Int((r[2] * 100).rounded()), Int((r[3] * 100).rounded()))
        let label =
            "Crop area, \(pw) by \(ph) percent. Arrow keys move it, Shift for larger steps, Enter confirms, Esc cancels."
        ZStack(alignment: .topLeading) {
            Rectangle().fill(tokens(.accent).opacity(0.1))
                .overlay { Rectangle().strokeBorder(tokens(.accent), lineWidth: 2) }
                .overlay { FocusRingShape(on: focus == .frame, tokens: tokens, cornerRadius: 0) }
                .frame(width: w, height: h)
                .overlay(alignment: .leading) { handle(.cropHandleLeft, "Crop left edge").offset(x: -7) }
                .overlay(alignment: .trailing) { handle(.cropHandleRight, "Crop right edge").offset(x: 7) }
                .overlay(alignment: .top) { handle(.top, "Crop top edge").offset(y: -7) }
                .overlay(alignment: .bottom) { handle(.bottom, "Crop bottom edge").offset(y: 7) }
                .contentShape(.rect)
                .focusable()
                .focused($focus, equals: .frame)
                .focusEffectDisabled()
                .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow]) { key(.move, $0) }
                .onKeyPress(keys: [.return]) { _ in
                    model.confirmCrop()
                    return .handled
                }
                .offset(x: r[0] * size.width, y: r[1] * size.height)
                .gesture(
                    DragGesture(minimumDistance: 0, coordinateSpace: .named("crop")).onChanged { drag in
                        let start = from ?? model.cropDraft
                        from = start
                        guard size.width > 0, size.height > 0, drag.translation != .zero else { return }
                        model.cropNudge(
                            .move, dx: drag.translation.width / size.width, dy: drag.translation.height / size.height,
                            from: start)
                    }
                    .onEnded { _ in from = nil })
                .accessibilityElement(children: .contain)
                .accessibilityLabel(Text(verbatim: label))
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .coordinateSpace(.named("crop"))
        .onAppear { focus = .frame }
    }

    /// A 14 pt square on the middle of an edge; focusable, and its arrows resize that edge, not move the frame.
    private func handle(_ edge: CropHandle, _ label: String) -> some View {
        Rectangle().fill(tokens(.text))
            .overlay { Rectangle().strokeBorder(tokens(.line), lineWidth: 1) }
            .overlay { FocusRingShape(on: focus == .edge(edge), tokens: tokens, cornerRadius: 0) }
            .frame(width: 14, height: 14)
            .focusable()
            .focused($focus, equals: .edge(edge))
            .focusEffectDisabled()
            // Enter on an edge is not Confirm (only the frame's own Enter is), so it stops here.
            .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .return]) { press in
                press.key == .return ? .handled : key(edge, press)
            }
            .accessibilityElement()
            .accessibilityLabel(Text(verbatim: label))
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

/// "Confirm crop" and "Cancel crop", bottom centre of the canvas where the action bar sits when no crop is on.
struct CropBar: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View {
        HStack(spacing: 8) {
            Button("Confirm crop") { model.confirmCrop() }
                .buttonStyle(.borderedProminent)
                .tint(tokens(.accent))
            Button("Cancel crop") { model.cancelCrop() }
        }
        .onKeyPress(.escape) {
            model.cancelCrop()
            return .handled
        }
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
