// SPDX-License-Identifier: GPL-3.0-or-later
// Draw a line and Guided in Crop (S15 §3.5): the lines over the photo and the line of help in the panel. Drawing and
// input only; what the lines do to the photo is the core's answer (`EditModel.drawLine`).
import RawflowKit
import struct RawflowProtocol.GuideLine
import SwiftUI

extension GuideLine {
    init(_ a: CGPoint, _ b: CGPoint) { self.init(x0: a.x, x1: b.x, y0: a.y, y1: b.y) }

    func end(_ second: Bool) -> CGPoint { second ? CGPoint(x: x1, y: y1) : CGPoint(x: x0, y: y0) }

    func moving(_ second: Bool, to p: CGPoint) -> GuideLine { second ? GuideLine(end(false), p) : GuideLine(p, end(true)) }
}

/// Over the whole uncropped photo (`size`) while a mode is on: takes the pointer, and draws the lines. Arrow keys move
/// the end placed last (⇧ further), Delete removes its line.
struct LevelLines: View {
    let model: EditModel
    let mode: LevelMode
    let size: CGSize
    let tokens: Tokens
    let focus: FocusState<CropOverlay.Part?>.Binding
    @State private var placing: Placing?
    /// This press began where nothing can be placed.
    @State private var ignored = false
    /// The lines last drawn, shown until the photo of the newest answer is on screen.
    @State private var still: [GuideLine] = []
    @State private var pointer: CGPoint?
    @GestureState private var pressing = false

    private struct Placing {
        /// The end that is moved; nil for a new line.
        let end: GuideEnd?
        var line: GuideLine
        var second: Bool { end?.second ?? true }
        let from: CGPoint
        /// `DocPath.geometryKey` at the press: a line is of no use on a photo that has turned since.
        let key: String
        /// The lines at the press: an undo or Delete meanwhile makes `end` another line's.
        let guides: [GuideLine]
        var moved = false
    }

    private static let magnifier: CGFloat = 110
    private static let enlarge = 3.0
    /// Half an end's target, and how far a press must go to be a drag.
    private static let reach = UIPolicy.minimumTarget / 2
    private static let slop = 3.0

    /// The photo on screen is the one the document describes.
    private var current: Bool { model.shownGeometry == DocPath.geometryKey(model.doc) }
    private var guides: [GuideLine] {
        guard mode == .guided else { return [] }
        return current || model.guides.isEmpty ? model.guides : still
    }
    private var full: Bool { mode == .guided && model.guides.count >= EditModel.maxGuides }

    var body: some View {
        let guides = guides
        let near = pointer.flatMap { end(at: $0, in: guides) }
        Canvas { ctx, _ in draw(&ctx, guides) }
            .frame(width: size.width, height: size.height)
            .contentShape(.rect)
            .pointerStyle(placing?.end != nil ? .grabActive : near != nil ? .grabIdle : full ? .default : .rectSelection)
            .onContinuousHover { phase in
                if case .active(let p) = phase { pointer = p } else { pointer = nil }
            }
            .gesture(drag(guides))
            .overlay(alignment: .topLeading) {
                if let at = magnified(near), let frame = model.frame {
                    PickLoupe(frame: frame, photo: size, at: at, zoom: Self.enlarge, tokens: tokens, side: Self.magnifier)
                        .offset(PickLoupe.corner(for: at, in: size, side: Self.magnifier))
                        .allowsHitTesting(false)
                }
            }
            .focusable()
            .focused(focus, equals: .lines)
            .focusEffectDisabled()
            .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow]) { nudge($0) }
            .onKeyPress(keys: [.delete, .deleteForward]) { _ in
                if mode == .guided { model.removeGuide() }
                return .handled
            }
            .accessibilityElement()
            .accessibilityLabel(mode == .guided ? "Guided lines" : "Draw a line")
            .accessibilityValue(Text(verbatim: mode == .guided ? "\(guides.count) of \(EditModel.maxGuides)" : ""))
            .onChange(of: guides, initial: true) { _, now in still = now }
            .onChange(of: pressing) { _, now in if !now { finish() } }
            .onChange(of: mode, initial: true) {
                placing = nil
                if startedByPointer || !model.toolPanelFocused { focus.wrappedValue = .lines }
            }
    }

    // MARK: Drawing

    private func at(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x * size.width, y: p.y * size.height) }

    private func draw(_ ctx: inout GraphicsContext, _ guides: [GuideLine]) {
        for (i, line) in guides.enumerated() where placing?.end?.line != i {
            stroke(&ctx, line, picked: model.level.picked?.line == i)
        }
        if let line = placing.flatMap({ $0.moved || $0.end != nil ? $0.line : nil }) ?? model.level.sent {
            stroke(&ctx, line, picked: true)
        }
    }

    /// Light on dark or dark on light, so one of the two shows on any photo.
    private func stroke(_ ctx: inout GraphicsContext, _ line: GuideLine, picked: Bool) {
        let ends = [at(line.end(false)), at(line.end(true))]
        let path = Path { $0.addLines(ends) }
        ctx.stroke(path, with: .color(tokens(.bg)), style: StrokeStyle(lineWidth: 4, lineCap: .round))
        ctx.stroke(path, with: .color(tokens(.text)), style: StrokeStyle(lineWidth: 1.5, lineCap: .round))
        guard mode == .guided else { return }
        for p in ends {
            // The picked line's ends are larger, so colour is not the only sign.
            let r: CGFloat = picked ? 6 : 4.5
            let dot = Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r))
            ctx.fill(dot, with: .color(tokens(picked ? .accent : .bg)))
            ctx.stroke(dot, with: .color(tokens(.bg)), lineWidth: 4)
            ctx.stroke(dot, with: .color(tokens(.text)), lineWidth: 1.5)
        }
    }

    /// Where the magnifier looks: the end being placed, or where a press would place or take one.
    private func magnified(_ near: GuideEnd?) -> CGPoint? {
        guard mode == .guided else { return nil }
        if let placing { return at(placing.line.end(placing.second)) }
        return pressing || (full && near == nil) ? nil : pointer
    }

    // MARK: Input

    private func end(at p: CGPoint, in guides: [GuideLine]) -> GuideEnd? {
        let ends = guides.indices.flatMap { i in [false, true].map { GuideEnd(line: i, second: $0) } }
        let far = { (e: GuideEnd) in
            let q = at(guides[e.line].end(e.second))
            return hypot(q.x - p.x, q.y - p.y)
        }
        return ends.filter { far($0) <= Self.reach }.min { far($0) < far($1) }
    }

    private func drag(_ guides: [GuideLine]) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { drag in
                guard !ignored else { return }
                guard var now = placing else { return begin(at: drag.location, guides) }
                pointer = drag.location
                if hypot(drag.location.x - now.from.x, drag.location.y - now.from.y) > Self.slop { now.moved = true }
                guard now.moved else { return }
                let to = unitPoint(drag.location, in: CGRect(origin: .zero, size: size))
                now.line = now.line.moving(now.second, to: to)
                placing = now
            }
            .updating($pressing) { _, state, _ in state = true }
            .onEnded { _ in finish() }
    }

    /// While an answer or its photo is on the way the press waits, and starts where the pointer is by then.
    private func begin(at p: CGPoint, _ guides: [GuideLine]) {
        focus.wrappedValue = .lines
        guard current, model.crop.settled else { return }
        let key = DocPath.geometryKey(model.doc)
        if let end = end(at: p, in: guides) {
            model.level.picked = end
            placing = Placing(end: end, line: guides[end.line], from: p, key: key, guides: guides)
        } else if full {
            ignored = true
        } else {
            let start = unitPoint(p, in: CGRect(origin: .zero, size: size))
            placing = Placing(end: nil, line: GuideLine(start, start), from: p, key: key, guides: guides)
        }
    }

    private func finish() {
        ignored = false
        guard let done = placing else { return }
        placing = nil
        guard done.moved, done.key == DocPath.geometryKey(model.doc) else { return }
        guard longEnough(done.line) else { return model.refuseLine() }
        guard let end = done.end else { return model.drawLine(done.line) }
        if model.guides == done.guides { model.moveGuide(end, to: done.line) }
    }

    /// Its two ends can be told apart, and it is over the core's least length, 2 % of the long side: Guided's first line
    /// is not sent alone, so the core would refuse it only with the second.
    private func longEnough(_ line: GuideLine) -> Bool {
        let (a, b) = (at(line.end(false)), at(line.end(true)))
        return hypot(b.x - a.x, b.y - a.y) >= max(UIPolicy.minimumTarget, 0.025 * max(size.width, size.height))
    }

    /// Always handled: the photo's own arrows would open another photo.
    private func nudge(_ press: KeyPress) -> KeyPress.Result {
        guard mode == .guided, placing == nil, current, model.crop.settled, let end = model.level.picked,
            model.guides.indices.contains(end.line)
        else { return .handled }
        let by = press.modifiers.contains(.shift) ? 10.0 : 1.0
        var p = at(model.guides[end.line].end(end.second))
        switch press.key {
        case .leftArrow: p.x -= by
        case .rightArrow: p.x += by
        case .upArrow: p.y -= by
        default: p.y += by
        }
        let to = CGPoint(x: p.x / size.width, y: p.y / size.height)
        let line = model.guides[end.line].moving(end.second, to: to)
        if longEnough(line) { model.moveGuide(end, to: line) }
        return .handled
    }
}

/// Under the two buttons: what to do next, or why the last line changed nothing. Its lines are kept for the longest.
struct LevelHint: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        let note = model.levelNote
        Label {
            Text(verbatim: note ?? hint).foregroundStyle(tokens(note == nil ? .muted : .text))
        } icon: {
            if note != nil { Image(systemName: NoticeKind.warning.symbol).foregroundStyle(tokens(.warning)) }
        }
        .font(.scale(.caption))
        .lineLimit(4, reservesSpace: true)
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }

    private var hint: String {
        switch (model.level.mode, model.guides.count) {
        case (nil, _): "One line levels the photo. Two to four lines also straighten leaning walls."
        case (.line, _): "Drag along anything that should be level or upright, such as the horizon. Esc ends it."
        case (.guided, 0): "Draw a line along an edge that should be straight, such as a wall."
        case (.guided, 1): "Now draw a second line. The photo corrects when you let go."
        case (.guided, EditModel.maxGuides): "Four lines is the most. Drag an end to move it, or remove a line."
        case (.guided, _): "Add another line, or drag an end to move it."
        }
    }
}
