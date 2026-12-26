// SPDX-License-Identifier: GPL-3.0-or-later
// The Masks tool: the selected mask's handles and the brush over the photo (`MaskOverlay`), and the right panel's controls
// while it is on (`MaskPanel`). Layout, drawing and input only: the state is `EditModel`'s, the maths `MaskLayout`'s.
import RawflowKit
import struct RawflowProtocol.LocalMask
import SwiftUI

extension MaskLayout.Kind {
    fileprivate var symbol: String {
        switch self {
        case .linear: "square.bottomhalf.filled"
        case .radial: "circle.dashed"
        case .brush: "paintbrush.pointed"
        case .people: "person"
        case .sky: "cloud"
        }
    }
}

/// Over the whole canvas while the tool is on. With the brush on a drag paints; else a drag on a handle moves it, and any
/// other drag moves the photo when it is zoomed in.
struct MaskOverlay: View {
    let model: EditModel
    let tokens: Tokens
    /// The photo takes the keyboard, so the tool's keys work after a click.
    let takeFocus: () -> Void
    @State private var pointer: CGPoint?
    @State private var press: Press?
    /// Resets by itself when a drag is cancelled, which `onEnded` does not report.
    @GestureState private var pressing = false

    private struct Press {
        let paints: Bool
        let grip: MaskLayout.Grip?
        /// The stroke so far, in fractions of the shown photo.
        var path: [CGPoint] = []
        var moved = false
        var last = CGSize.zero
    }

    private static let slop: CGFloat = 3
    private static let knob: CGFloat = 5

    var body: some View {
        let map = model.maskMap
        let grips = model.maskGrips
        let held = model.maskDrag
        let lines = grips.isEmpty ? [] : model.maskAt.flatMap { model.maskMarks?.masks[$0] }?.flatMap(\.lines) ?? []
        let brush = model.maskBrush.r
        let now = press.flatMap { $0.paints ? LaidStroke(path: $0.path, r: brush, erase: model.erasing) : nil }
        let strokes = model.showBefore ? [] : model.laidStrokes + [now].compactMap { $0 }
        let ring = model.brushing && !model.spaceHeld ? pointer : nil
        Canvas { ctx, _ in
            guard let map else { return }
            for stroke in strokes { draw(stroke, map, ctx) }
            for line in lines {
                var path = Path()
                path.addLines(line.filter { $0.count == 2 }.map { map.point(u: $0[0], v: $0[1]) })
                ctx.outlined(path, tokens(.accent), StrokeStyle(lineWidth: 1.5), tokens)
            }
            for grip in grips {
                let on = held.map { $0.grip.part == grip.part && $0.grip.handle == grip.handle } ?? false
                let at = on ? held?.at ?? .zero : CGPoint(x: grip.u, y: grip.v)
                let c = map.point(u: at.x, v: at.y)
                let knob = circle(c, Self.knob)
                ctx.fill(knob, with: .color(tokens(on ? .accent : .text)))
                ctx.outlined(knob, tokens(.accent), StrokeStyle(lineWidth: 1.5), tokens)
            }
            if let ring { ctx.outlined(circle(ring, map.radius(brush)), tokens(.accent), StrokeStyle(lineWidth: 1), tokens) }
        }
        .contentShape(.rect)
        .pointerStyle(model.brushing && !model.spaceHeld ? .rectSelection : nil)
        .onContinuousHover { phase in
            if case .active(let p) = phase { pointer = p } else { pointer = nil }
        }
        .gesture(
            DragGesture(minimumDistance: 0)
                .updating($pressing) { _, down, _ in down = true }
                .onChanged { drag($0) }
                .onEnded { _ in end() }
        )
        .onChange(of: pressing) { _, down in if !down { end() } }
        .onDisappear { end() }
        .accessibilityHidden(true)  // the panel's list and sliders are their accessible form
    }

    private func drag(_ drag: DragGesture.Value) {
        pointer = drag.location
        if press == nil { takeFocus() }
        let paints = model.brushing && !model.showBefore
        var now = press ?? Press(paints: paints, grip: paints ? nil : model.maskHit(drag.startLocation))
        let first = press == nil
        defer { press = now }
        if now.paints {
            guard let map = model.maskMap else { return }
            if first { now.path.append(map.fraction(drag.startLocation)) }
            if drag.translation != .zero { now.path.append(map.fraction(drag.location)) }
            return
        }
        if !now.moved, hypot(drag.translation.width, drag.translation.height) >= Self.slop {
            now.moved = true
            if let grip = now.grip { model.beginMaskDrag(grip) }
        }
        guard now.moved else { return }
        if now.grip != nil {
            model.moveMaskDrag(drag.translation)
        } else if model.isZoomedIn {
            model.panBy(dx: now.last.width - drag.translation.width, dy: now.last.height - drag.translation.height)
        }
        now.last = drag.translation
    }

    private func end() {
        guard let done = press else { return }
        press = nil
        if done.paints { model.paintMask(done.path) } else if done.moved, done.grip != nil { model.maskGesture(false) }
    }

    private func circle(_ c: CGPoint, _ r: CGFloat) -> Path {
        Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
    }

    /// The path of the brush, without its soft edge: the core's own answer has that.
    private func draw(_ stroke: LaidStroke, _ map: RetouchMap, _ ctx: GraphicsContext) {
        let points = stroke.path.map { map.point(u: $0.x, v: $0.y) }
        let colour = GraphicsContext.Shading.color(tokens(stroke.erase ? .bg : .accent).opacity(0.4))
        guard points.count > 1 else {
            if let only = points.first { ctx.fill(circle(only, map.radius(stroke.r)), with: colour) }
            return
        }
        var path = Path()
        path.addLines(points)
        ctx.stroke(
            path, with: colour, style: StrokeStyle(lineWidth: 2 * map.radius(stroke.r), lineCap: .round, lineJoin: .round))
    }
}

/// What can have the focus in `MaskPanel`.
private enum MaskStop: Hashable {
    case clear, add(MaskLayout.Kind), download, eye(Int), mask(Int), show, paint, erase
    case slider(String), more, invert, cancel, done
}

/// The Masks tool's controls, in the right panel while it is on. ↑ ↓ move the focus from row to row and ← → along a row of
/// buttons, or change a slider; a mask's row selects it as it takes the focus.
struct MaskPanel: View {
    @Bindable var model: EditModel
    let extras: ExtrasModel
    let tokens: Tokens
    @FocusState private var focus: MaskStop?

    /// In `EditModel.openSections`: open for the app run.
    private static let more = "masks.more"

    var body: some View {
        let masks = model.masks
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Masks")
                    .font(.scale(.body)).fontWeight(.semibold).foregroundStyle(tokens(.text))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                Button("Delete all", action: model.clearMasks)
                    .kitButton(.secondary, tokens)
                    .help("Delete every mask")
                    .pressStop($focus, equals: .clear, tokens: tokens, press: model.clearMasks)
                    .disabled(masks.isEmpty || model.controlsOff)
            }
            .padding(.horizontal, Scale.Space.m)
            .padding(.top, Scale.Space.m)
            ScrollView {
                VStack(alignment: .leading, spacing: Scale.Space.m) {
                    add(full: masks.count >= MaskLayout.most)
                    list(masks)
                    if model.brushing { brush }
                    if let mask = model.mask { adjust(mask) }
                }
                .padding(Scale.Space.m)
                .disabled(model.controlsOff)
            }
            .clipped()
            ToolFooter(
                tokens: tokens, focus: $focus, stops: (.cancel, .done), cancel: model.cancelMasks, done: model.confirmMasks)
        }
        .font(.scale(.label))
        // The tool's keys work here as on the photo. Not Backspace: on a slider it resets, on a row it deletes the mask.
        .onKeyPress(keys: ["m", "\\"]) { model.app.key($0, focus: .canvas) }
        .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow]) { move($0, masks) }
        .onChange(of: focus) { if case .mask(let i) = focus, i != model.maskAt { model.selectMask(i) } }
    }

    // MARK: Groups

    private static let rows: [[MaskLayout.Kind]] = [[.linear, .radial], [.brush, .people, .sky]]

    private func add(full: Bool) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            PanelSubheader(title: "Add", tokens: tokens)
            ForEach(Self.rows, id: \.self) { kinds in
                HStack(spacing: Scale.Space.xs) {
                    ForEach(kinds, id: \.self) { kind in
                        Button(MaskLayout.title(kind), systemImage: kind.symbol) { model.addMask(kind) }
                            .kitButton(.secondary, tokens)
                            .help(Text(verbatim: MaskLayout.help(kind)))
                            .accessibilityLabel(Text(verbatim: "Add \(MaskLayout.title(kind))"))
                            .pressStop($focus, equals: .add(kind), tokens: tokens) { model.addMask(kind) }
                    }
                }
            }
            .disabled(full)
            if full {
                NoticeLine(.warning, "A photo can have \(MaskLayout.most) masks. Delete one to add another.", tokens)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if model.peopleMissing { download }
        }
    }

    /// The people download, as in Settings › Extras.
    private var download: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            Text("Finding people needs a one-time download.")
            if let people = extras.models?.first(where: { $0.id == "subject" }) {
                ExtrasRow(m: extras, model: people, tokens: tokens)
                    .rowFocus($focus, equals: .download, tokens: tokens)
                    .onKeyPress(keys: [.space, .return]) { press in
                        if press.phase == .down, people.state == .notInstalled { Task { await extras.download(people) } }
                        return .handled
                    }
            } else if let why = extras.failed {
                AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await extras.load() } })
            }
        }
    }

    private func list(_ masks: [LocalMask]) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            PanelSubheader(title: "Masks (\(masks.count))", tokens: tokens)
            if masks.isEmpty {
                Text("Change just part of the photo. Add a mask to start.").foregroundStyle(tokens(.muted))
                    .fixedSize(horizontal: false, vertical: true)
            }
            ForEach(Array(zip(masks, MaskLayout.names(masks)).enumerated()), id: \.offset) { i, mask in
                row(i, mask.0, mask.1)
            }
            if model.mask != nil {
                ToolSwitch(
                    name: "Show mask", on: $model.showMask, help: "Tint what the selected mask covers", tokens: tokens,
                    focus: $focus, stop: .show)
            }
        }
    }

    private func row(_ i: Int, _ mask: LocalMask, _ name: String) -> some View {
        let picked = model.maskAt == i
        let on = mask.off != true
        let turn = { model.setMaskOff(i, on) }
        return VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Scale.Space.xs) {
                Button(on ? "Turn off \(name)" : "Turn on \(name)", systemImage: on ? "eye" : "eye.slash", action: turn)
                    .kitButton(.icon(), tokens)
                    .help(Text(verbatim: on ? "Turn off \(name)" : "Turn on \(name)"))
                    .pressStop($focus, equals: .eye(i), tokens: tokens, press: turn)
                Button { model.selectMask(i) } label: {
                    HStack(spacing: Scale.Space.s) {
                        Image(systemName: MaskLayout.kind(mask).symbol).accessibilityHidden(true)
                        Text(verbatim: name)
                    }
                }
                .kitButton(.row(on: picked), tokens)
                .accessibilityLabel(Text(verbatim: "\(name), \(on ? "on" : "off")"))
                .accessibilityAddTraits(picked ? .isSelected : [])
                .pressStop($focus, equals: .mask(i), tokens: tokens) { model.selectMask(i) }
                .onKeyPress(keys: [.delete, .deleteForward]) { press in
                    if press.phase == .down { remove(i) }
                    return .handled
                }
                Menu {
                    Button("Duplicate") { model.duplicateMask(i) }.disabled(model.masks.count >= MaskLayout.most)
                    Button("Reset adjustments") { model.resetMask(i) }.disabled(mask.adjust == nil)
                    Button("Delete", role: .destructive) { remove(i) }
                } label: {
                    Image(systemName: "ellipsis").frame(width: UIPolicy.minimumTarget, height: UIPolicy.minimumTarget)
                        .contentShape(.rect)
                }
                .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                .accessibilityLabel(Text(verbatim: "More for \(name)"))
                .help("Duplicate, reset or delete")
            }
            if let note = model.maskNote(i) {
                NoticeLine(.warning, note, tokens).fixedSize(horizontal: false, vertical: true)
            } else if model.findingPeople(i) {
                Text("Finding people…").foregroundStyle(tokens(.muted))
            }
        }
    }

    private func remove(_ i: Int) {
        focus = model.masks.count > 1 ? .mask(max(0, i - 1)) : .add(.linear)
        model.removeMask(i)
    }

    private var brush: some View {
        VStack(alignment: .leading, spacing: 0) {
            if model.mask == nil {
                Text("Paint on the photo to start the mask.").foregroundStyle(tokens(.muted))
            } else {
                Text(verbatim: model.erasing ? "Paint on the photo to take away." : "Paint on the photo to add.")
                    .foregroundStyle(tokens(.muted))
            }
            slider("size", "Size", MaskLayout.size(radius: model.maskBrush.r), 1...100, help: "Size of the brush", hold: { _ in }) {
                model.maskBrush.r = MaskLayout.radius(size: $0.rounded())
            }
            slider(
                "soft", "Soft edge", (model.maskBrush.soft * 100).rounded(), 0...100, help: "How gently the brush fades out",
                hold: { _ in }
            ) { model.maskBrush.soft = $0.rounded() / 100 }
        }
    }

    private func adjust(_ mask: LocalMask) -> some View {
        let light = MaskLayout.brightness(mask.range?.luma)
        return VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: "Adjust", tokens: tokens)
            ForEach(MaskLayout.front) { slider($0, mask) }
            percent("amount", "Amount", mask.amount ?? 1, 1, help: "How strongly the whole mask acts", model.setMaskAmount)
            Disclosure(title: "More", open: model.open(Self.more), tokens: tokens).focused($focus, equals: .more)
            if model.openSections.contains(Self.more) {
                ForEach(MaskLayout.more) { slider($0, mask) }
                percent("from", "Brightness from", light.from, 0, help: "Leaves out what is darker than this") {
                    model.setMaskBrightness(from: $0)
                }
                percent("to", "Brightness to", light.to, 1, help: "Leaves out what is brighter than this") {
                    model.setMaskBrightness(to: $0)
                }
            }
            PanelSubheader(title: "Area", tokens: tokens)
            ForEach(Array(mask.parts.enumerated()), id: \.offset) { i, part in
                if case .radial(_, let feather, _, _, _, _) = part.shape {
                    percent("feather \(i)", "Soft edge", feather, 0.5, help: "How gently the oval fades out") {
                        model.setMaskFeather(i, $0)
                    }
                }
            }
            HStack(spacing: Scale.Space.xs) {
                brushButton("Add with brush", .paint, erase: false)
                brushButton("Erase with brush", .erase, erase: true)
            }
            .padding(.vertical, Scale.Space.xs)
            ToolSwitch(
                name: "Invert", on: Binding(get: { mask.invert == true }, set: { model.setMaskInvert($0) }),
                help: "Change everything but this area", tokens: tokens, focus: $focus, stop: .invert)
        }
    }

    private func brushButton(_ name: String, _ stop: MaskStop, erase: Bool) -> some View {
        let on = model.brushing && model.erasing == erase
        let press = { model.toggleBrush(erase: erase) }
        return Button(action: press) { Text(verbatim: name) }
            .kitButton(.chip(on: on), tokens)
            .accessibilityAddTraits(on ? .isSelected : [])
            .pressStop($focus, equals: stop, tokens: tokens, press: press)
    }

    // MARK: Sliders

    private func slider(_ s: MaskLayout.Slider, _ mask: LocalMask) -> some View {
        slider(
            s.id, s.label, s.value(mask), s.range, step: s.step, origin: 0, help: "Double-click the name to reset",
            reset: { model.setMask(s, 0) }, hold: model.maskGesture
        ) { model.setMask(s, $0) }
    }

    /// 0 to 1 in the document, shown and moved in hundredths.
    private func percent(
        _ id: String, _ name: String, _ value: Double, _ normal: Double, help: String, _ set: @escaping (Double) -> Void
    ) -> some View {
        slider(
            id, name, (value * 100).rounded(), 0...100, help: help, reset: { set(normal) }, hold: model.maskGesture
        ) { set($0.rounded() / 100) }
    }

    private func slider(
        _ id: String, _ name: String, _ value: Double, _ range: ClosedRange<Double>, step: Double = 1,
        origin: Double? = nil, help: String, reset: (() -> Void)? = nil, hold: @escaping (Bool) -> Void,
        _ set: @escaping (Double) -> Void
    ) -> some View {
        ToolSlider(
            name: name, value: value, range: range, step: step, origin: origin, help: help, tokens: tokens, focus: $focus,
            stop: .slider(id), set: set, reset: reset, hold: hold, done: model.confirmMasks)
    }

    // MARK: Focus

    /// The stops as drawn, row by row.
    private func stops(_ masks: [LocalMask]) -> [[MaskStop]] {
        var all: [[MaskStop]] = masks.isEmpty ? [] : [[.clear]]
        if masks.count < MaskLayout.most { all += Self.rows.map { $0.map(MaskStop.add) } }
        if model.peopleMissing, extras.models != nil { all.append([.download]) }
        all += masks.indices.map { [.eye($0), .mask($0)] }
        if model.mask != nil { all.append([.show]) }
        if model.brushing { all += [[.slider("size")], [.slider("soft")]] }
        if let mask = model.mask {
            all += (MaskLayout.front.map(\.id) + ["amount"]).map { [.slider($0)] } + [[.more]]
            if model.openSections.contains(Self.more) {
                all += (MaskLayout.more.map(\.id) + ["from", "to"]).map { [.slider($0)] }
            }
            all += mask.parts.enumerated().compactMap { if case .radial = $1.shape { [.slider("feather \($0)")] } else { nil } }
            all += [[.paint, .erase], [.invert]]
        }
        return all + [[.cancel, .done]]
    }

    private func move(_ press: KeyPress, _ masks: [LocalMask]) -> KeyPress.Result {
        let stops = stops(masks)
        guard press.modifiers.isDisjoint(with: [.command, .option, .shift]), let focus,
            let line = stops.firstIndex(where: { $0.contains(focus) }), let at = stops[line].firstIndex(of: focus)
        else { return .ignored }
        let by = press.key == .downArrow || press.key == .rightArrow ? 1 : -1
        if press.key == .upArrow || press.key == .downArrow {
            guard stops.indices.contains(line + by) else { return .handled }
            let next = stops[line + by]
            self.focus = next.first { if case .mask = $0 { true } else { $0 == .done } } ?? next.first
        } else if stops[line].count == 1 {
            return .ignored  // a slider, a switch or More has its own ← →
        } else if stops[line].indices.contains(at + by) {
            self.focus = stops[line][at + by]
        }
        return .handled
    }
}
