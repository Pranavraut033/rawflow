// SPDX-License-Identifier: GPL-3.0-or-later
// The tone curve editor (Tauri `Composites.tsx` Curve): Reset, the channels, the graph, the readout and Add point.
// Layout, drawing and input only. Every point rule (order, spacing, the 16-point limit, the drawn line) is the core's
// `edit_curve`, asked through `EditModel`; a drag previews like a slider and commits once on release.
import RawflowKit
import enum RawflowProtocol.CurveChannel
import enum RawflowProtocol.CurveOp
import enum RawflowProtocol.JSON
import struct RawflowProtocol.PanelControl
import SwiftUI

/// The names of the parts of the light, each centred on its line.
struct PartNames: View {
    var token = Token.muted
    /// The one whose places the photo shows.
    var lit: Int?
    let tokens: Tokens

    var body: some View {
        GeometryReader { geo in
            ForEach(Array(CurveRow.parts.enumerated()), id: \.element.name) { i, part in
                Text(verbatim: part.name).font(.scale(.caption))
                    .foregroundStyle(tokens(lit == nil ? token : lit == i ? .text : .muted)).fixedSize()
                    .position(x: part.x * geo.size.width, y: geo.size.height / 2)
            }
        }
        .frame(height: Scale.Space.l)
        .accessibilityHidden(true)
    }
}

/// Pointing at a part of the light for a moment lights up its places in the photo; leaving ends it (S15 §3.9).
private struct LightsParts: ViewModifier {
    let model: EditModel
    let onCurve: Bool
    @State private var width = 0.0
    @State private var over: Int?

    func body(content: Content) -> some View {
        content
            .contentShape(.rect)
            .onGeometryChange(for: Double.self) { $0.size.width } action: { width = $0 }
            .onContinuousHover { phase in
                if case .active(let p) = phase, width > 0 { over = CurveRow.part(at: p.x / width) } else { over = nil }
            }
            .task(id: over) {
                guard let over else { return model.litPart = nil }
                if model.litPart == nil { try? await Task.sleep(for: .milliseconds(150)) }
                guard !Task.isCancelled, !model.schedule.inGesture, NSEvent.pressedMouseButtons == 0 else { return }
                model.litOnCurve = onCurve
                model.litPart = over
            }
            .onDisappear { model.litPart = nil }
    }
}

extension View {
    func lightsParts(_ model: EditModel, onCurve: Bool = false) -> some View {
        modifier(LightsParts(model: model, onCurve: onCurve))
    }
}

struct CurveRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    /// "?" beside the title.
    var explain: AnyView?
    /// The point with the keyboard focus.
    @FocusState private var focused: Int?
    @Environment(\.panelFocus) private var panel
    @Environment(\.panelSection) private var section
    @Namespace private var space
    /// Counts channel changes made by a click: only those slide the pill.
    @State private var clicks = 0
    /// A press is on the graph; `removing` when it was the second press on a point, which removed it.
    @State private var pressed = false
    @State private var removing = false
    /// A press on a waiting point: it becomes a real one only when it is moved.
    @State private var held: CGPoint?
    /// The last press on a point, for the double press that removes it.
    @State private var last: (index: Int, time: Date)?

    private static let channels: [(channel: CurveChannel, name: String, token: Token)] = [
        (.luma, "Luma", .text), (.r, "Red", .danger), (.g, "Green", .success), (.b, "Blue", .info),
    ]
    /// Two presses on one point this close together remove it (Tauri `DOUBLE_PRESS_MS`).
    private static let doublePress = 0.350
    /// The graph is drawn in Tauri's 256-unit box: dots, hit radius and dashes scale from it.
    private static let side = 256.0
    private static let hitRadius = 12.0
    /// The named parts of the light, each with a line and a point that waits on it (S15 §3.9).
    static let parts: [(name: String, x: Double)] = [
        ("Blacks", 0.08), ("Shadows", 0.28), ("Midtones", 0.5), ("Highlights", 0.72), ("Whites", 0.92),
    ]

    /// The brightness a part covers: its borders are half way to the lines beside it, and the outer two reach the ends.
    static func range(of part: Int) -> [Double] {
        [
            part == 0 ? 0 : (parts[part - 1].x + parts[part].x) / 2,
            part == parts.count - 1 ? 1 : (parts[part].x + parts[part + 1].x) / 2,
        ]
    }

    static func part(at x: Double) -> Int { parts.indices.last { range(of: $0)[0] <= x } ?? 0 }

    /// The waiting points: on the line drawn, where no real point is near. Untouched, they are not saved.
    private static func waiting(_ points: [[Double]], _ samples: [Double]) -> [CGPoint] {
        guard samples.count > 1 else { return [] }
        return parts.map(\.x).filter { x in !points.contains { abs($0[0] - x) < 0.06 } }.map { x in
            CGPoint(x: x, y: min(1, max(0, samples[Int((x * Double(samples.count - 1)).rounded())])))
        }
    }

    /// What a drag up and a drag down in a colour's curve lead to.
    private static func ends(_ channel: CurveChannel) -> (up: String, down: String)? {
        switch channel {
        case .luma: nil
        case .r: ("Red", "Cyan")
        case .g: ("Green", "Magenta")
        case .b: ("Blue", "Yellow")
        }
    }

    private var current: (channel: CurveChannel, name: String, token: Token) {
        Self.channels.first { $0.channel == model.curveChannel } ?? Self.channels[0]
    }

    private static func to255(_ v: Double) -> Int { Int((v * 255).rounded()) }

    private static func canResetCurve(_ curveDoc: JSON?, channel: CurveChannel) -> Bool {
        guard let raw = curveDoc.flatMap({ DocPath.get($0, channel.rawValue) }) else { return false }
        guard case .array(let pts) = raw, pts.count == 2,
            case .array(let p0) = pts[0], p0.count == 2,
            case .array(let p1) = pts[1], p1.count == 2,
            let x0 = p0[0].number, let y0 = p0[1].number,
            let x1 = p1[0].number, let y1 = p1[1].number
        else { return true }
        return !(x0 == 0 && y0 == 0 && x1 == 1 && y1 == 1)
    }

    private var canReset: Bool {
        !model.controlsOff && Self.canResetCurve(model.curveDoc, channel: current.channel)
    }

    var body: some View {
        let ch = current
        let points = model.curvePoints
        let shown = model.curveActive.flatMap { points.indices.contains($0) ? points[$0] : nil }
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            PanelSubheader(title: control.label, tokens: tokens) {
                explain
                Button("Reset") { model.curveOp(.reset) }
                    .kitButton(.chip(on: false), tokens)
                    .disabled(!canReset)
                    .accessibilityLabel(Text(verbatim: "Reset \(ch.name) curve"))
                    .help(Text(verbatim: "Reset \(ch.name) curve"))
            }
            channels
            VStack(spacing: Scale.Space.xs / 2) {
                graph(ch, points)
                // Under the graph, so no name lies over the line or a point.
                PartNames(lit: model.litPart, tokens: tokens).lightsParts(model, onCurve: true)
                    .help("Point at a name to see its places in the photo")
            }
            HStack {
                Text(verbatim: shown.map { "Input \(Self.to255($0[0])) · Output \(Self.to255($0[1]))" }
                    ?? "Drag or click to add")
                    .font(.scale(.caption))
                    .foregroundStyle(tokens(.muted))
                    .monospacedDigit()
                    .lineLimit(1)
                Spacer()
                Button("Add point") { model.curveOp(.add) }
                    .kitButton(.chip(on: false), tokens)
                    .disabled(model.controlsOff || !model.curveCanAdd)
                    .help(Text(verbatim: "Add point to \(ch.name) curve"))
            }
        }
        // Only the curve part of the document matters here; a slider frame elsewhere asks nothing. A channel change
        // reads from `setCurveChannel`.
        .onChange(of: model.curveDoc, initial: true) { model.curveRead() }
        .onDisappear { focusLeft() }
        .onChange(of: focused) { _, now in
            if now != nil { model.curveFocus = section } else { focusLeft() }
            if let now { model.curveActive = now } else if !model.curveDragging { model.curveActive = nil }
        }
        .onChange(of: model.curveActive) { _, now in if let now, focused != now { focused = now } }
    }

    private func focusLeft() { if model.curveFocus == section { model.curveFocus = nil } }

    /// The channels as a segmented control as wide as the panel, each a dot of its colour and one letter. It looks as the
    /// kit's `SlidingTabs` pill, which can neither fill a width nor hold a dot. ← and → change the channel, Return goes to
    /// the curve's points.
    private var channels: some View {
        HStack(spacing: 0) {
            ForEach(Self.channels, id: \.name) { c in
                let on = model.curveChannel == c.channel
                Button {
                    if startedByPointer { clicks += 1 }
                    model.setCurveChannel(c.channel)
                } label: {
                    HStack(spacing: Scale.Space.xs) {
                        Circle().fill(tokens(c.token))
                            .overlay { Circle().strokeBorder(tokens(on ? .onAccent : .line)) }
                            .frame(width: Scale.Space.s, height: Scale.Space.s)
                        Text(verbatim: String(c.name.prefix(1))).foregroundStyle(tokens(on ? .onAccent : .muted))
                    }
                    .frame(maxWidth: .infinity, minHeight: UIPolicy.minimumTarget)
                    .background {
                        if on {
                            RoundedRectangle(cornerRadius: Scale.Radius.small).fill(tokens(.accent))
                                .matchedGeometryEffect(id: "channel", in: space)
                        }
                    }
                    .contentShape(.rect)
                }
                .ringButton(tokens)
                .help(Text(verbatim: "\(c.name) curve channel"))
                .accessibilityLabel(Text(verbatim: c.name))
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .fontWeight(.medium)
        .background { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
        .motion(.move, value: clicks)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Curve channel")
        .accessibilityAddTraits(.isTabBar)
        .panelStop(control.id, ring: tokens)
        .onPanelKey { key in
            switch key {
            case .step(let by) where abs(by) == 1:
                let next = (Self.channels.firstIndex { $0.channel == model.curveChannel } ?? 0) + Int(by)
                if Self.channels.indices.contains(next) { model.setCurveChannel(Self.channels[next].channel) }
            case .enter: focused = 0
            case .reset: if canReset { model.curveOp(.reset) }
            default: return false
            }
            return true
        }
    }

    // MARK: The graph

    private func graph(_ ch: (channel: CurveChannel, name: String, token: Token), _ points: [[Double]]) -> some View {
        let samples = model.curveSamples
        let active = model.curveActive
        let bins = model.histogram.map { h in
            switch ch.channel {
            case .luma: h.luma
            case .r: h.r
            case .g: h.g
            case .b: h.b
            }
        }
        // The preset's curve for this channel (nil: the preset has none), drawn dashed under the photo's.
        let preset = model.fineMeta.flatMap { m in
            switch ch.channel {
            case .luma: m.curve.luma
            case .r: m.curve.r
            case .g: m.curve.g
            case .b: m.curve.b
            }
        }
        return GeometryReader { geo in
            let size = geo.size
            ZStack {
                Canvas { ctx, size in
                    draw(&ctx, size, ch.token, points: points, samples: samples, preset: preset, bins: bins, active: active)
                }
                .accessibilityHidden(true)
                ForEach(points.indices, id: \.self) { i in
                    // A focusable, pointer-transparent stand-in for the dot: the graph's gesture does the pointer.
                    Color.clear.frame(width: 24, height: 24)
                        .focusable()
                        .focused($focused, equals: i)
                        .focusEffectDisabled()
                        .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .delete, .deleteForward]) {
                            key($0, i)
                        }
                        // Tab goes round the points; Esc goes back to the channels.
                        .onPanelKey { key in
                            switch key {
                            case .region(let back): focused = (i + (back ? points.count - 1 : 1)) % points.count
                            case .leave: panel?.wrappedValue = PanelStop(section: section, control: control.id)
                            default: return false
                            }
                            return true
                        }
                        .position(x: points[i][0] * size.width, y: (1 - points[i][1]) * size.height)
                        .allowsHitTesting(false)
                        .accessibilityElement()
                        .accessibilityLabel(Text(verbatim: "\(ch.name) point \(i + 1)"))
                        .accessibilityValue(
                            Text(verbatim: "input \(Self.to255(points[i][0])), output \(Self.to255(points[i][1]))")
                        )
                        .accessibilityAdjustableAction { direction in
                            switch direction {
                            case .increment: model.curveKey(i, dx: 0, dy: 1.0 / 255)
                            case .decrement: model.curveKey(i, dx: 0, dy: -1.0 / 255)
                            @unknown default: break
                            }
                        }
                }
            }
            .frame(width: size.width, height: size.height)
            .contentShape(.rect)
            .pointerStyle(pressed ? .grabActive : .rectSelection)
            .gesture(drag(in: size, points: points))
        }
        .aspectRatio(1, contentMode: .fit)
        .help("Click to add a point, drag to shape · double-click removes · Return on the channels goes to the points: arrow keys nudge one (⇧ larger step), Tab goes to the next, Delete removes it, Esc goes back")
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "\(ch.name) curve"))
    }

    private func draw(
        _ ctx: inout GraphicsContext, _ size: CGSize, _ token: Token, points: [[Double]], samples: [Double],
        preset: [Double]?, bins: [Int]?, active: Int?
    ) {
        let k = size.width / Self.side
        let ends = Self.ends(model.curveChannel)
        let box = Path(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: Scale.Radius.medium)
        ctx.fill(box, with: .color(tokens(.bg)))
        ctx.clip(to: box)
        if let bins, bins.count > 1 {
            let peak = Double(max(1, bins.max() ?? 1))
            var fill = Path()
            fill.move(to: CGPoint(x: 0, y: size.height))
            for (i, n) in bins.enumerated() {
                fill.addLine(
                    to: CGPoint(
                        x: size.width * Double(i) / Double(bins.count - 1),
                        y: size.height - Double(n) / peak * size.height * 0.9))
            }
            fill.addLine(to: CGPoint(x: size.width, y: size.height))
            ctx.fill(fill, with: .color(tokens(token).opacity(0.15)))
        }
        var grid = Path()
        for part in Self.parts {
            grid.move(to: CGPoint(x: part.x * size.width, y: 0))
            grid.addLine(to: CGPoint(x: part.x * size.width, y: size.height))
        }
        ctx.stroke(grid, with: .color(tokens(.line)), lineWidth: 1)
        var diagonal = Path()
        diagonal.move(to: CGPoint(x: 0, y: size.height))
        diagonal.addLine(to: CGPoint(x: size.width, y: 0))
        ctx.stroke(
            diagonal, with: .color(tokens(.muted).opacity(0.5)), style: StrokeStyle(lineWidth: 1, dash: [4 * k, 4 * k]))
        if let preset, preset.count > 1 {
            var dashed = Path()
            for (i, y) in preset.enumerated() {
                let p = CGPoint(
                    x: size.width * Double(i) / Double(preset.count - 1), y: size.height * (1 - min(1, max(0, y))))
                if i == 0 { dashed.move(to: p) } else { dashed.addLine(to: p) }
            }
            ctx.stroke(dashed, with: .color(tokens(.muted)), style: StrokeStyle(lineWidth: 1.5, dash: [5 * k, 3 * k]))
        }
        if samples.count > 1 {
            var line = Path()
            for (i, y) in samples.enumerated() {
                let p = CGPoint(
                    x: size.width * Double(i) / Double(samples.count - 1), y: size.height * (1 - min(1, max(0, y))))
                if i == 0 { line.move(to: p) } else { line.addLine(to: p) }
            }
            ctx.stroke(line, with: .color(tokens(token)), lineWidth: 2)
        }
        if let ends {
            let inset = Scale.Space.s
            for (words, at, anchor) in [
                ("More \(ends.up.lowercased())", CGPoint(x: inset, y: inset), UnitPoint.topLeading),
                ("More \(ends.down.lowercased())", CGPoint(x: size.width - inset, y: size.height - inset), .bottomTrailing),
            ] {
                ctx.draw(Text(verbatim: words).font(.scale(.caption)).foregroundStyle(tokens(.muted)), at: at, anchor: anchor)
            }
        }
        for p in Self.waiting(points, samples) {
            let r = 4 * k
            let c = CGPoint(x: p.x * size.width, y: (1 - p.y) * size.height)
            let dot = Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
            ctx.fill(dot, with: .color(tokens(.bg)))
            ctx.stroke(dot, with: .color(tokens(.muted)), lineWidth: 1.5)
        }
        for (i, p) in points.enumerated() {
            let r = (active == i ? 7 : 5.5) * k
            let c = CGPoint(x: p[0] * size.width, y: (1 - p[1]) * size.height)
            let dot = Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
            ctx.fill(dot, with: .color(active == i ? tokens(.accent) : tokens(.bg)))
            ctx.stroke(dot, with: .color(focused == i ? tokens(.accent) : tokens(.text)), lineWidth: 2)
        }
        ctx.stroke(box, with: .color(tokens(.line)), lineWidth: 1)
    }

    // MARK: Input

    /// A press on a point drags it; a press on empty graph asks the core for a point there and drags that; a second
    /// press on an interior point within 350 ms removes it.
    private func drag(in size: CGSize, points: [[Double]]) -> some Gesture {
        DragGesture(minimumDistance: 0).onChanged { v in
            let rect = CGRect(origin: .zero, size: size)
            guard pressed else {
                pressed = true
                let hit = nearest(v.startLocation, in: size, points: points)
                if let hit, hit > 0, hit < points.count - 1, let last, last.index == hit,
                    v.time.timeIntervalSince(last.time) < Self.doublePress
                {
                    self.last = nil
                    removing = true
                    return model.curveRemove(hit)
                }
                last = hit.map { ($0, v.time) }
                focused = hit
                if hit == nil,
                    let p = Self.waiting(points, model.curveSamples).first(where: {
                        hypot($0.x * size.width - v.startLocation.x, (1 - $0.y) * size.height - v.startLocation.y)
                            <= Self.hitRadius * size.width / Self.side
                    })
                {
                    held = p
                    return
                }
                model.curveBegin(hit: hit, at: unitPointFlipped(v.startLocation, in: rect))
                return
            }
            if let p = held {
                guard hypot(v.translation.width, v.translation.height) > 2 else { return }
                held = nil
                model.curveBegin(hit: nil, at: p)
            }
            if !removing { model.curveMove(to: unitPointFlipped(v.location, in: rect)) }
        }
        .onEnded { _ in
            if !removing, held == nil { model.curveEnd() }
            held = nil
            pressed = false
            removing = false
        }
    }

    /// The point whose dot (24 pt across at the 256 pt graph) holds `p`, the nearest if several do.
    private func nearest(_ p: CGPoint, in size: CGSize, points: [[Double]]) -> Int? {
        let reach = Self.hitRadius * size.width / Self.side
        let near = points.enumerated().map { i, q in
            (i, hypot(q[0] * size.width - p.x, (1 - q[1]) * size.height - p.y))
        }
        return near.filter { $0.1 <= reach }.min { $0.1 < $1.1 }?.0
    }

    /// Arrows move the point 1/255 (10/255 with ⇧), Delete removes it; ⌘, ⌃ and ⌥ keys are left alone.
    private func key(_ press: KeyPress, _ i: Int) -> KeyPress.Result {
        guard press.modifiers.isDisjoint(with: [.command, .control, .option]) else { return .ignored }
        let step = (press.modifiers.contains(.shift) ? 10.0 : 1.0) / 255
        switch press.key {
        case .leftArrow: model.curveKey(i, dx: -step, dy: 0)
        case .rightArrow: model.curveKey(i, dx: step, dy: 0)
        case .upArrow: model.curveKey(i, dx: 0, dy: step)
        case .downArrow: model.curveKey(i, dx: 0, dy: -step)
        default: model.curveRemove(i)
        }
        return .handled
    }
}
