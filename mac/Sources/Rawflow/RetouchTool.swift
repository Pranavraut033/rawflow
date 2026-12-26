// SPDX-License-Identifier: GPL-3.0-or-later
// The retouch tool: the spots' rings and the brush over the photo (`RetouchOverlay`), and the right panel's controls
// while it is on (`RetouchPanel`). Layout, drawing and input only: the state is `EditModel`'s, the maths `RetouchLayout`'s.
import RawflowKit
import struct RawflowProtocol.RetouchMark
import enum RawflowProtocol.SpotKind
import SwiftUI

extension SpotKind {
    fileprivate var symbol: String {
        switch self {
        case .heal: "bandage"
        case .redEye: "eye"
        case .clone: "plus.square.on.square"
        }
    }
    /// The ring's colour; the kinds differ in shape too, as a red-eye spot has no second ring.
    fileprivate var token: Token { self == .redEye ? .info : .accent }
}

/// Over the whole canvas while the tool is on. A click on empty photo adds a spot and a click on a ring selects it; a drag
/// on a ring moves it, and any other drag moves the photo when it is zoomed in.
struct RetouchOverlay: View {
    let model: EditModel
    let tokens: Tokens
    /// The photo takes the keyboard, so the tool's keys work after a click.
    let takeFocus: () -> Void
    @State private var pointer: CGPoint?
    @State private var press: Press?
    /// Resets by itself when a drag is cancelled, which `onEnded` does not report.
    @GestureState private var pressing = false

    private struct Press {
        let hit: RetouchLayout.Hit?
        var moved = false
        var last = CGSize.zero
    }

    /// A press that moves less than this is a click, in points.
    private static let slop: CGFloat = 4

    var body: some View {
        let map = model.retouchMap
        let marks = model.retouchShown && !model.showBefore ? model.retouchMarks?.marks ?? [] : []
        let selected = model.retouchAt
        let brush = press?.moved == true || model.spaceHeld ? nil : pointer
        let (radius, mode) = (model.brushRadius, model.retouchMode)
        Canvas { ctx, _ in
            guard let map else { return }
            for (i, mark) in marks.enumerated() where i != selected { draw(mark, selected: false, map, ctx) }
            if let selected, marks.indices.contains(selected) { draw(marks[selected], selected: true, map, ctx) }
            if let brush { ring(brush, radius, tokens(mode.token), width: 1, ctx) }
        }
        .contentShape(.rect)
        .pointerStyle(model.spaceHeld ? nil : .rectSelection)
        .onContinuousHover { phase in
            if case .active(let p) = phase { pointer = p } else { pointer = nil }
        }
        .gesture(
            DragGesture(minimumDistance: 0)
                .updating($pressing) { _, down, _ in down = true }
                .onChanged { drag($0) }
                .onEnded { drag in
                    let still = hypot(drag.translation.width, drag.translation.height) < Self.slop
                    if still, press?.moved != true, model.spotHit(drag.startLocation) == nil {
                        model.addSpot(drag.startLocation)
                    }
                    end()
                }
        )
        .onChange(of: pressing) { _, down in if !down { end() } }
        .onDisappear { end() }
        .accessibilityHidden(true)  // the panel's list is their accessible form
    }

    private func drag(_ drag: DragGesture.Value) {
        pointer = drag.location
        var now = press ?? Press(hit: model.spotHit(drag.startLocation))
        if press == nil {
            takeFocus()
            if let hit = now.hit { model.selectSpot(hit.index) }
        }
        if !now.moved, hypot(drag.translation.width, drag.translation.height) >= Self.slop {
            now.moved = true
            if let hit = now.hit { model.beginSpotDrag(hit) }
        }
        if now.moved {
            if now.hit != nil {
                model.moveSpotDrag(drag.translation)
            } else if model.isZoomedIn {
                model.panBy(dx: now.last.width - drag.translation.width, dy: now.last.height - drag.translation.height)
            }
            now.last = drag.translation
        }
        press = now
    }

    private func end() {
        guard let done = press else { return }
        press = nil
        if done.moved, done.hit != nil { model.releaseSpotDrag() }
    }

    private func draw(_ mark: RetouchMark, selected: Bool, _ map: RetouchMap, _ ctx: GraphicsContext) {
        let colour = tokens((mark.su == nil ? SpotKind.redEye : .heal).token).opacity(selected ? 1 : 0.8)
        let width: CGFloat = selected ? 3 : 1.5
        let (at, radius) = (map.point(u: mark.u, v: mark.v), map.radius(mark.r))
        if let su = mark.su, let sv = mark.sv {
            let from = map.point(u: su, v: sv)
            let apart = hypot(from.x - at.x, from.y - at.y)
            if apart > 2 * radius {  // from edge to edge
                let (dx, dy) = ((from.x - at.x) / apart * radius, (from.y - at.y) / apart * radius)
                var line = Path()
                line.move(to: CGPoint(x: at.x + dx, y: at.y + dy))
                line.addLine(to: CGPoint(x: from.x - dx, y: from.y - dy))
                stroke(line, colour, StrokeStyle(lineWidth: 1), ctx)
            }
            ring(from, radius, colour, width: width, dash: [5, 4], ctx)
        }
        ring(at, radius, colour, width: width, ctx)
    }

    private func ring(
        _ c: CGPoint, _ radius: CGFloat, _ colour: Color, width: CGFloat, dash: [CGFloat] = [], _ ctx: GraphicsContext
    ) {
        let circle = Path(ellipseIn: CGRect(x: c.x - radius, y: c.y - radius, width: 2 * radius, height: 2 * radius))
        stroke(circle, colour, StrokeStyle(lineWidth: width, dash: dash), ctx)
    }

    /// The colour on a wider line of the background's, so it shows on any photo.
    private func stroke(_ path: Path, _ colour: Color, _ style: StrokeStyle, _ ctx: GraphicsContext) {
        var under = style
        under.lineWidth += 2
        ctx.stroke(path, with: .color(tokens(.bg).opacity(0.5)), style: under)
        ctx.stroke(path, with: .color(colour), style: style)
    }
}

/// What can have the focus in `RetouchPanel`.
private enum RetouchStop: Hashable {
    case reset, mode, size, edge, show, spot(Int), remove(Int), cancel, done
}

/// The retouch tool's controls, in the right panel while it is on. ↑ ↓ move the focus from row to row and ← → along a row
/// of buttons, or change a slider; a spot's row, its bin too, selects it as it takes the focus.
struct RetouchPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @FocusState private var focus: RetouchStop?

    var body: some View {
        let kinds = model.spots.map(\.kind)
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Retouch")
                    .font(.scale(.body)).fontWeight(.semibold).foregroundStyle(tokens(.text))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                Button("Reset all", action: model.clearSpots)
                    .kitButton(.secondary, tokens)
                    .help("Remove every spot")
                    .pressStop($focus, equals: .reset, tokens: tokens, press: model.clearSpots)
                    .disabled(kinds.isEmpty || model.controlsOff)
            }
            .padding(.horizontal, Scale.Space.m)
            .padding(.top, Scale.Space.m)
            ScrollViewReader { scroller in
                ScrollView {
                    VStack(alignment: .leading, spacing: Scale.Space.m) {
                        mode
                        sliders
                        show
                        list(kinds)
                    }
                    .padding(Scale.Space.m)
                    .disabled(model.controlsOff)
                }
                .clipped()
                .onChange(of: model.retouchAt) { _, at in if let at { scroller.scrollTo(at) } }
            }
            footer
        }
        .font(.scale(.label))
        // The tool's keys work here as on the photo; SwiftUI asks this view before the focused control.
        .onKeyPress(keys: [.delete, .deleteForward, "[", "]", "h", "b", "\\"]) { press in
            let row = row
            let count = model.spots.count
            defer { if model.spots.count < count, let row { stand(on: row) } }
            return model.app.key(press, focus: .canvas)
        }
        .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow]) { move($0, kinds.count) }
        // Backspace removes the selected spot, so that is always the row the keyboard is on.
        .onChange(of: focus) { if let row { model.selectSpot(row) } }
    }

    // MARK: Groups

    private var mode: some View {
        let modes = RetouchLayout.modes
        let lesson =
            switch model.retouchMode {
            case .heal: "Click a blemish. The dashed circle is where it copies from; drag it if the patch looks wrong."
            case .clone: "Click what you want to cover. Drag the dashed circle to the part you want copied there."
            case .redEye: "Click the red part of each eye."
            }
        return VStack(alignment: .leading, spacing: Scale.Space.s) {
            SlidingTabs(
                items: modes, selection: Binding(get: { model.retouchMode }, set: { model.setRetouchMode($0) }),
                look: .pill, tokens: tokens,
                help: RetouchLayout.help,
                title: RetouchLayout.title
            )
            .accessibilityLabel("Retouch mode")
            .rowFocus($focus, equals: .mode, tokens: tokens)
            .onKeyPress(keys: [.leftArrow, .rightArrow]) { press in
                model.setRetouchMode(RetouchLayout.mode(model.retouchMode, by: press.key == .leftArrow ? -1 : 1))
                return .handled
            }
            .onKeyPress(.return) {
                model.confirmRetouch()
                return .handled
            }
            if model.learningMode {
                Text(verbatim: lesson).foregroundStyle(tokens(.muted)).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var sliders: some View {
        let brush = model.retouchBrush
        return VStack(alignment: .leading, spacing: 0) {
            slider(.size, "Size", RetouchLayout.size(radius: brush.r), 1...100, help: "Size of the spot ([ and ])") {
                model.setBrush(size: $0)
            }
            slider(
                .edge, "Soft edge", (brush.feather * 100).rounded(), 0...100, help: "How gently the spot fades out"
            ) { model.setBrush(feather: $0.rounded() / 100) }
        }
    }

    private var show: some View {
        HStack {
            Text("Show spots").foregroundStyle(tokens(.muted)).accessibilityHidden(true)
            Spacer(minLength: 0)
            Toggle("Show spots", isOn: $model.retouchShown)
                .labelsHidden().toggleStyle(.switch).controlSize(.mini)
        }
        .frame(height: PanelGrid.rowHeight)
        .help(Text(verbatim: EditView.tip("Show the spots on the photo", "retouch.show_spots", model.app.router)))
        .rowFocus($focus, equals: .show, tokens: tokens)
        .onKeyPress(keys: [.space, .return]) { press in
            if press.phase == .down { model.retouchShown.toggle() }
            return .handled
        }
    }

    private func list(_ kinds: [SpotKind]) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            PanelSubheader(title: "Spots (\(kinds.count))", tokens: tokens)
            if kinds.count >= RetouchLayout.most {
                NoticeLine(.warning, "A photo can hold \(RetouchLayout.most) spots. Remove one to add another.", tokens)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if kinds.isEmpty {
                Text("No spots yet. Click the photo to add one.").foregroundStyle(tokens(.muted))
            }
            ForEach(Array(zip(kinds, RetouchLayout.names(kinds)).enumerated()), id: \.offset) { i, spot in
                spotRow(i, spot.0, spot.1).id(i)
            }
        }
    }

    private func spotRow(_ i: Int, _ kind: SpotKind, _ name: String) -> some View {
        let on = model.retouchAt == i
        return HStack(spacing: Scale.Space.xs) {
            Button { model.selectSpot(i) } label: {
                HStack(spacing: Scale.Space.s) {
                    Image(systemName: kind.symbol).accessibilityHidden(true)
                    Text(verbatim: name)
                }
            }
            .kitButton(.row(on: on), tokens)
            .accessibilityLabel(Text(verbatim: name))
            .accessibilityAddTraits(on ? .isSelected : [])
            .pressStop($focus, equals: .spot(i), tokens: tokens) { model.selectSpot(i) }
            Button("Remove \(name)", systemImage: "trash") { model.removeSpot(i) }
                .kitButton(.icon(), tokens)
                .help(Text(verbatim: "Remove \(name)"))
                .pressStop($focus, equals: .remove(i), tokens: tokens) {
                    model.removeSpot(i)
                    stand(on: i)
                }
        }
    }

    private var footer: some View {
        HStack(spacing: Scale.Space.s) {
            Spacer(minLength: 0)
            Button("Cancel", action: model.cancelRetouch)
                .kitButton(.secondary, tokens)
                .help("Cancel (Esc)")
                .pressStop($focus, equals: .cancel, tokens: tokens, press: model.cancelRetouch)
            Button("Done", action: model.confirmRetouch)
                .kitButton(.primary, tokens)
                .help("Done (Return)")
                .pressStop($focus, equals: .done, tokens: tokens, press: model.confirmRetouch)
        }
        .padding(Scale.Space.m)
        .overlay(alignment: .top) { Rectangle().fill(tokens(.line)).frame(height: 1).accessibilityHidden(true) }
    }

    /// A slider's two lines, as `SliderRow`: the name and value, then the slider across the row.
    private func slider(
        _ stop: RetouchStop, _ name: String, _ value: Double, _ range: ClosedRange<Double>, help: String,
        _ set: @escaping (Double) -> Void
    ) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(verbatim: name).foregroundStyle(tokens(.muted))
                Spacer(minLength: 0)
                Text(verbatim: "\(Int(value))").monospacedDigit().foregroundStyle(tokens(.text))
            }
            .frame(height: PanelGrid.rowHeight)
            .accessibilityHidden(true)
            KitSlider(value: value, range: range, label: name, tokens: tokens, set: set, onEditingChanged: model.gesture)
                .accessibilityValue(Text(verbatim: "\(Int(value))"))
                .accessibilityAdjustableAction { set(value + ($0 == .increment ? 1 : -1)) }
                .focused($focus, equals: stop)
                .onPanelKey { key in
                    switch key {
                    case .step(let by) where abs(by) >= 1: set(min(range.upperBound, max(range.lowerBound, value + by)))
                    case .enter: model.confirmRetouch()
                    default: return false
                    }
                    return true
                }
        }
        .help(Text(verbatim: help))
    }

    // MARK: Focus

    /// The list row the keyboard is on.
    private var row: Int? {
        switch focus {
        case .spot(let i), .remove(let i): i
        default: nil
        }
    }

    /// After a key removed a spot: on to the one that took its place, or the last.
    private func stand(on row: Int) {
        let at = min(row, model.spots.count - 1)
        focus = at < 0 ? .mode : .spot(at)
        if at >= 0 { model.selectSpot(at) }
    }

    private func move(_ press: KeyPress, _ count: Int) -> KeyPress.Result {
        let stops: [[RetouchStop]] =
            (count > 0 ? [[.reset]] : []) + [[.mode], [.size], [.edge], [.show]]
            + (0..<count).map { [.spot($0), .remove($0)] } + [[.cancel, .done]]
        guard press.modifiers.isDisjoint(with: [.command, .option, .shift]), let focus,
            let line = stops.firstIndex(where: { $0.contains(focus) }), let at = stops[line].firstIndex(of: focus)
        else { return .ignored }
        let by = press.key == .downArrow || press.key == .rightArrow ? 1 : -1
        if press.key == .upArrow || press.key == .downArrow {
            guard stops.indices.contains(line + by) else { return .handled }
            let next = stops[line + by]
            // Straight down the bins, when that is the column.
            if case .remove = focus, case .remove = next.last { self.focus = next.last } else {
                self.focus = next.first { $0 == .done } ?? next.first
            }
        } else if stops[line].count == 1 {
            return .ignored  // a slider or the mode has its own ← →
        } else if stops[line].indices.contains(at + by) {
            self.focus = stops[line][at + by]
        }
        return .handled
    }
}
