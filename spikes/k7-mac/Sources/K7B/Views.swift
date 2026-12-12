// SPDX-License-Identifier: GPL-3.0-or-later
// K7B: the Edit view layout (header | rail · canvas · panel | filmstrip | footer), native controls.
import AppKit
import SwiftUI

// Dark-theme tokens (app/src/theme.css "darkroom/dark").
extension Color {
    init(hex: UInt32) {
        self.init(.sRGB, red: Double(hex >> 16 & 0xFF) / 255, green: Double(hex >> 8 & 0xFF) / 255,
                  blue: Double(hex & 0xFF) / 255)
    }
    static let bg = Color(hex: 0x0A0A0A), surface = Color(hex: 0x141414), line = Color(hex: 0x262626)
    static let text = Color(hex: 0xF0F0F0), muted = Color(hex: 0xA3A3A3), surround = Color(hex: 0x1F1F1F)
    static let accent = Color(hex: 0xFF4D6A), onAccent = Color(hex: 0x0A0A0A), info = Color(hex: 0x5BB7FF)
    static let success = Color(hex: 0x91D98D), danger = Color(hex: 0xE37863)
}

extension View {
    /// Liquid Glass on macOS 26, a material before it. Chrome only, never the photo surround.
    @ViewBuilder func chrome<S: Shape>(_ shape: S) -> some View {
        if #available(macOS 26, *) {
            self.glassEffect(.regular, in: shape)
        } else {
            self.background(.ultraThinMaterial, in: shape)
        }
    }

    func card() -> some View {
        chrome(RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.line))
            .shadow(color: .black.opacity(0.4), radius: 12, y: 4)
    }
}

struct Divider18: View {
    var body: some View { Rectangle().fill(Color.line).frame(width: 1, height: 18).padding(.horizontal, 4) }
}

struct IconButton: View {
    let symbol: String
    let label: String
    var pressed = false
    var action: () -> Void = {}  // ponytail: an empty action is an inert, out-of-scope control

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 14, weight: .regular))
                .frame(width: 28, height: 28)
                .foregroundStyle(pressed ? Color.onAccent : Color.muted)
                .background(pressed ? Color.accent : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(label)
    }
}

struct SmallButton: View {
    let title: String
    var symbol: String?
    var action: () -> Void = {}
    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if let symbol { Image(systemName: symbol) }
                Text(title)
            }
            .font(.system(size: 11)).padding(.horizontal, 8).frame(height: 24)
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.line))
        }
        .buttonStyle(.plain)
    }
}

// MARK: - screen

struct EditScreen: View {
    let m: Model

    var body: some View {
        VStack(spacing: 0) {
            Header(m: m, ui: m.ui, history: m.history)
            VStack(spacing: 0) {
                HStack(spacing: 0) {
                    ToolRail(m: m, ui: m.ui)
                    PhotoColumn(m: m, ui: m.ui)
                    RightPanel(m: m)
                        .frame(width: 288)
                }
                Filmstrip(m: m, lib: m.lib)
            }
            Footer(m: m, stats: m.stats, lib: m.lib)
        }
        .background(Color.bg)
        .foregroundStyle(Color.text)
        .font(.system(size: 12))
        .background(DisplayLinkHost().frame(width: 0, height: 0))
    }
}

struct Header: View {
    let m: Model
    @Bindable var ui: UI
    let history: History

    var body: some View {
        HStack(spacing: 6) {
            HStack(spacing: 6) {
                Circle().fill(Color.accent).frame(width: 8, height: 8)
                Text("rawflow").bold()
            }.padding(.horizontal, 4)
            // ponytail: Library segment is inert; Edit is the only live view.
            Picker("", selection: .constant(1)) {
                Text("Library").tag(0)
                Text("Edit").tag(1)
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
            Divider18()
            HStack(spacing: 4) {
                IconButton(symbol: "arrow.uturn.backward", label: "Undo ⌘Z") { m.undo(-1) }
                    .disabled(history.cursor <= 0).opacity(history.cursor <= 0 ? 0.4 : 1)
                IconButton(symbol: "arrow.uturn.forward", label: "Redo ⇧⌘Z") { m.undo(1) }
                    .disabled(history.cursor >= history.entries.count - 1)
                    .opacity(history.cursor >= history.entries.count - 1 ? 0.4 : 1)
                IconButton(symbol: "rectangle.split.2x1", label: "Before/After", pressed: ui.beforeOn) {
                    m.setBefore(!ui.beforeOn)
                }
                Divider18()
                IconButton(symbol: "minus.magnifyingglass", label: "Zoom out") { ui.zoom100 = false }
                Button(ui.zoom100 ? "100%" : "Fit") { ui.zoom100.toggle() }
                    .buttonStyle(.plain).monospacedDigit().font(.system(size: 11))
                    .frame(minWidth: 48, minHeight: 28)
                IconButton(symbol: "plus.magnifyingglass", label: "Zoom in") { ui.zoom100 = true }
            }
            Spacer()
            HStack(spacing: 6) {
                Divider18()
                IconButton(symbol: "sdcard", label: "Import from card")
                IconButton(symbol: "square.stack.3d.up", label: "Presets")
                IconButton(symbol: "arrow.triangle.2.circlepath", label: "Export/Sync")
                IconButton(symbol: "gearshape", label: "Settings")
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 38)
        .background(Color.surface)
        .chrome(Rectangle())
        .overlay(alignment: .bottom) { Rectangle().fill(Color.line).frame(height: 1) }
    }
}

struct ToolRail: View {
    let m: Model
    @Bindable var ui: UI

    var body: some View {
        VStack(spacing: 4) {
            IconButton(symbol: "crop", label: "Crop (out of scope)", pressed: ui.crop) { ui.crop.toggle() }
            IconButton(symbol: "rotate.left", label: "Rotate left") { m.rotate(-90) }
            IconButton(symbol: "rotate.right", label: "Rotate right") { m.rotate(90) }
            IconButton(symbol: "arrow.left.and.right.righttriangle.left.righttriangle.right", label: "Flip horizontal") {
                m.edit.flipH.toggle(); m.commit("Flip horizontal")
            }
            IconButton(symbol: "arrow.up.and.down.righttriangle.up.righttriangle.down", label: "Flip vertical") {
                m.edit.flipV.toggle(); m.commit("Flip vertical")
            }
            IconButton(symbol: "level", label: "Level", pressed: ui.level) { ui.level.toggle() }
            // ponytail: the WB picker only toggles; sampling a point is out of scope.
            IconButton(symbol: "eyedropper", label: "White balance picker", pressed: ui.wbPick) { ui.wbPick.toggle() }
            Spacer()
        }
        .padding(.vertical, 8)
        .frame(width: 44)
        .frame(maxHeight: .infinity)
        .background(Color.surface)
        .chrome(Rectangle())
        .overlay(alignment: .trailing) { Rectangle().fill(Color.line).frame(width: 1) }
    }
}

// MARK: - photo column

struct PhotoColumn: View {
    let m: Model
    @Bindable var ui: UI

    var body: some View {
        ZStack {
            PhotoCanvas(m: m, frames: m.frames, ui: ui)
            if ui.level {
                VStack {
                    SliderRow(m: m, c: m.edit["geometry.straighten"])
                        .padding(.horizontal, 10).padding(.vertical, 6)
                        .frame(width: 416)
                        .card()
                    Spacer()
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 152).padding(.leading, 4)
            }
            VStack {
                Spacer()
                ActionBar(m: m, ui: ui).padding(.bottom, 12)
            }
            VStack {
                Spacer()
                HStack(spacing: 8) { StatusChips(frames: m.frames, ui: ui); Spacer() }.padding(8)
            }
            // Spike-only latency overlay, top right of the photo.
            VStack {
                HStack {
                    Spacer()
                    Text(m.stats.text).font(.system(size: 10, design: .monospaced)).lineLimit(2)
                        .frame(maxWidth: 340, alignment: .trailing)
                        .padding(4).background(Color.bg.opacity(0.75), in: RoundedRectangle(cornerRadius: 4))
                }
                Spacer()
            }
            .padding(8).allowsHitTesting(false)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .clipped()
    }
}

struct PhotoCanvas: View {
    let m: Model
    let frames: Frames
    @Bindable var ui: UI
    @State private var pan = CGSize.zero
    @State private var panStart = CGSize.zero

    var body: some View {
        GeometryReader { geo in
            let scale = NSScreen.main?.backingScaleFactor ?? 2
            ZStack {
                Color.surround
                if let img = frames.image {
                    let shown = Image(decorative: img, scale: scale).resizable().scaledToFit()
                    ZStack {
                        shown
                        if ui.beforeOn, let b = frames.before {
                            Image(decorative: b, scale: scale).resizable().scaledToFit()
                                .mask(alignment: .leading) {
                                    GeometryReader { g in Rectangle().frame(width: g.size.width * ui.divider) }
                                }
                        }
                        if ui.level { LevelGrid() }
                    }
                    .fixedSize(horizontal: false, vertical: false)
                    .padding(8)
                    // ponytail: frames are always rendered at Fit; 100% only magnifies the fit frame 2× and pans.
                    .scaleEffect(ui.zoom100 ? 2 : 1)
                    .offset(ui.zoom100 ? pan : .zero)
                    .gesture(DragGesture().onChanged { v in
                        guard ui.zoom100 else { return }
                        pan = CGSize(width: panStart.width + v.translation.width, height: panStart.height + v.translation.height)
                    }.onEnded { _ in panStart = pan })
                    if ui.beforeOn {
                        DividerBar(ui: ui, width: geo.size.width - 16).padding(.vertical, 8)
                    }
                }
            }
            .onAppear { setViewport(geo.size, scale) }
            .onChange(of: geo.size) { _, s in setViewport(s, scale) }
        }
    }

    private func setViewport(_ s: CGSize, _ scale: CGFloat) {
        let w = max(64, Int((s.width - 16) * scale)), h = max(64, Int((s.height - 16) * scale))
        guard (w, h) != m.preview.viewport else { return }
        m.preview.viewport = (w, h)
        m.preview.request()
    }
}

struct DividerBar: View {
    @Bindable var ui: UI
    let width: CGFloat
    var body: some View {
        Rectangle().fill(Color.text).frame(width: 8)
            .position(x: 8 + width * ui.divider, y: 0).frame(maxHeight: .infinity)
            .offset(y: 0)
            .gesture(DragGesture().onChanged { v in ui.divider = min(1, max(0, (v.location.x - 8) / width)) })
    }
}

struct LevelGrid: View {
    var body: some View {
        Canvas { ctx, size in
            for (n, a) in [(3, 0.55), (12, 0.18)] {
                var p = Path()
                for i in 1..<n {
                    let x = size.width * Double(i) / Double(n), y = size.height * Double(i) / Double(n)
                    p.move(to: CGPoint(x: x, y: 0)); p.addLine(to: CGPoint(x: x, y: size.height))
                    p.move(to: CGPoint(x: 0, y: y)); p.addLine(to: CGPoint(x: size.width, y: y))
                }
                ctx.stroke(p, with: .color(.white.opacity(a)), lineWidth: 1)
            }
        }
        .allowsHitTesting(false)
    }
}

struct StatusChips: View {
    let frames: Frames
    let ui: UI
    var body: some View {
        if frames.rendering {
            HStack(spacing: 4) { ProgressView().controlSize(.mini); Text("Rendering…") }
                .font(.system(size: 11)).padding(.horizontal, 4).background(Color.bg, in: RoundedRectangle(cornerRadius: 4))
        }
        if ui.wbPick {
            Text("Click a neutral grey").font(.system(size: 11)).padding(.horizontal, 4)
                .background(Color.bg, in: RoundedRectangle(cornerRadius: 4))
        }
    }
}

struct ActionBar: View {
    let m: Model
    @Bindable var ui: UI
    var body: some View {
        HStack(spacing: 2) {
            IconButton(symbol: "wand.and.stars", label: "Auto")
            IconButton(symbol: "doc.on.doc", label: "Copy edits")
            IconButton(symbol: "doc.on.clipboard", label: "Paste edits")
            SmallButton(title: "Reset to original", symbol: "arrow.counterclockwise") {
                m.edit.load([:]); m.commit("Reset to original")
            }
            Divider18()
            IconButton(symbol: "arrow.up.left.and.arrow.down.right", label: "1:1", pressed: ui.zoom100) { ui.zoom100.toggle() }
        }
        .padding(3)
        .card()
    }
}

// MARK: - right panel

struct RightPanel: View {
    let m: Model
    var body: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical) {
                VStack(alignment: .leading, spacing: 0) {
                    LookSection(m: m, ui: m.ui)
                    FineTune(m: m, ui: m.ui).id("finetune")
                }
            }
            // Sweep only: bring Fine-tune (histogram, Light sliders) to the top of the panel.
            .onChange(of: m.ui.panelToFineTune) { _, on in if on { proxy.scrollTo("finetune", anchor: .top) } }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { Vis.rects["panel"] = $0 }
        .background(Color.surface)
        .chrome(Rectangle())
        .overlay(alignment: .leading) { Rectangle().fill(Color.line).frame(width: 1) }
    }
}

struct LookSection: View {
    let m: Model
    @Bindable var ui: UI

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Look").font(.system(size: 14, weight: .semibold))
            // ponytail: Auto is inert (auto look is out of scope).
            Button {} label: {
                HStack(spacing: 8) {
                    Image(systemName: "sparkles").font(.system(size: 16))
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Auto").fontWeight(.semibold).lineLimit(1)
                        Text("Pick a look for this photo").font(.system(size: 11)).foregroundStyle(Color.muted)
                    }
                    Spacer()
                }
                .padding(10)
                .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.line))
            }
            .buttonStyle(.plain)
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").font(.system(size: 11)).foregroundStyle(Color.muted)
                TextField("Find a preset", text: $ui.search).textFieldStyle(.plain)
            }
            .padding(.horizontal, 8).frame(height: 28)
            .background(Color.bg, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.line))
            Shelves(m: m, ui: ui)
            PresetGrid(m: m, ui: ui)
            StrengthRow(m: m, c: m.edit["strength"], enabled: ui.preset != nil)
            HStack(spacing: 4) {
                IconButton(symbol: "square.and.arrow.down", label: "Save as preset")
                IconButton(symbol: "square.and.arrow.up", label: "Share")
                IconButton(symbol: "tray.and.arrow.down", label: "Import")
            }
        }
        .padding(10)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.line).frame(height: 1) }
    }
}

struct Shelves: View {
    let m: Model
    @Bindable var ui: UI
    var body: some View {
        let cats = ["All"] + Array(Set(m.presets.map(\.category))).sorted()
        FlowRow(spacing: 4) {
            ForEach(cats, id: \.self) { c in
                let on = ui.shelf == c
                Button(c.capitalized) { ui.shelf = c }
                    .buttonStyle(.plain).font(.system(size: 11)).padding(.horizontal, 10).frame(height: 24)
                    .foregroundStyle(on ? Color.onAccent : Color.text)
                    .background(on ? Color.accent : Color.clear, in: Capsule())
                    .overlay(Capsule().stroke(on ? Color.accent : Color.line))
            }
        }
    }
}

/// Wrapping row of chips.
struct FlowRow: Layout {
    var spacing: CGFloat
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = proposal.width ?? 268
        var x: CGFloat = 0, y: CGFloat = 0, row: CGFloat = 0
        for s in subviews {
            let z = s.sizeThatFits(.unspecified)
            if x + z.width > w { x = 0; y += row + spacing; row = 0 }
            x += z.width + spacing; row = max(row, z.height)
        }
        return CGSize(width: w, height: y + row)
    }
    func placeSubviews(in b: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = b.minX, y = b.minY, row: CGFloat = 0
        for s in subviews {
            let z = s.sizeThatFits(.unspecified)
            if x + z.width > b.maxX { x = b.minX; y += row + spacing; row = 0 }
            s.place(at: CGPoint(x: x, y: y), proposal: .unspecified)
            x += z.width + spacing; row = max(row, z.height)
        }
    }
}

struct PresetGrid: View {
    let m: Model
    @Bindable var ui: UI
    var body: some View {
        let shown = m.presets.filter {
            (ui.shelf == "All" || $0.category == ui.shelf)
                && (ui.search.isEmpty || $0.name.localizedCaseInsensitiveContains(ui.search))
        }
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 3), spacing: 6) {
            ForEach(shown) { p in
                // ponytail: preset cards select only; no engine thumbnails and no apply (the k7b data dir
                // has no installed presets, and an unknown preset would fail every render).
                Button { ui.preset = ui.preset == p.id ? nil : p.id } label: {
                    VStack(spacing: 0) {
                        Color.surround.aspectRatio(4 / 3, contentMode: .fit)
                        Text(p.name).font(.system(size: 11)).lineLimit(1).truncationMode(.tail)
                            .padding(.horizontal, 6).padding(.vertical, 4).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12)
                        .stroke(ui.preset == p.id ? Color.accent : Color.line, lineWidth: ui.preset == p.id ? 2 : 1))
                }
                .buttonStyle(.plain)
            }
        }
    }
}

struct StrengthRow: View {
    let m: Model
    @Bindable var c: Ctl
    let enabled: Bool
    var body: some View {
        HStack(spacing: 8) {
            Text("Strength").foregroundStyle(Color.muted).frame(width: 64, alignment: .leading)
            Slider(value: Binding(get: { c.value }, set: { m.changed(c, $0) }), in: c.min...c.max) { m.dragging(c, $0) }
                .controlSize(.small).tint(Color.accent)
            Text("\(Int((c.value * 100).rounded())) %").monospacedDigit().frame(width: 40, alignment: .trailing)
        }
        .disabled(!enabled).opacity(enabled ? 1 : 0.5)
    }
}

struct FineTune: View {
    let m: Model
    @Bindable var ui: UI
    var body: some View {
        DisclosureGroup(isExpanded: $ui.fineTune) {
            VStack(alignment: .leading, spacing: 0) {
                Info(m: m, ui: ui, frames: m.frames, lib: m.lib)
                Adjustments(m: m, ui: ui)
                HistoryFold(m: m, ui: ui, history: m.history)
            }
            .padding(.leading, -18)  // the native disclosure indents; the Tauri panel is full width
        } label: {
            Text("Fine-tune").font(.system(size: 14, weight: .semibold))
        }
        .padding(.horizontal, 10).padding(.vertical, 8)
    }
}

struct Info: View {
    let m: Model
    @Bindable var ui: UI
    let frames: Frames
    let lib: Lib
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HistogramView(h: frames.histo)
                .frame(height: 72)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { Vis.rects["histogram"] = $0 }
                .background(Color.bg, in: RoundedRectangle(cornerRadius: 4))
                .padding(.horizontal, 8).padding(.top, 8)
            // ponytail: clipping switches are inert (the wire protocol sends clip false).
            HStack(spacing: 12) {
                Toggle("Highlights", isOn: $ui.clipHi)
                Toggle("Shadows", isOn: $ui.clipLo)
                Spacer()
                Text("clipping").foregroundStyle(Color.muted)
            }
            .toggleStyle(.checkbox).tint(Color.accent).font(.system(size: 11))
            .padding(.horizontal, 10).padding(.vertical, 4)
            // ponytail: no EXIF on the wire; the line shows the file name only.
            Text(lib.items.indices.contains(lib.active) ? lib.items[lib.active].name : "")
                .font(.system(size: 11)).foregroundStyle(Color.muted).lineLimit(1)
                .padding(.horizontal, 10).padding(.vertical, 6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .overlay(alignment: .top) { Rectangle().fill(Color.line).frame(height: 1) }
        }
        .overlay(alignment: .bottom) { Rectangle().fill(Color.line).frame(height: 1) }
    }
}

struct HistogramView: View {
    let h: Histo?
    var body: some View {
        Canvas { ctx, size in
            Vis.histDraws += 1
            guard let h else { return }
            let top = h.top
            for (bins, col) in [(h.r, Color.danger), (h.g, Color.success), (h.b, Color.info), (h.luma, Color.text)] {
                var p = Path()
                for (i, v) in bins.enumerated() {
                    let pt = CGPoint(x: size.width * Double(i) / 255, y: size.height * (1 - v / top))
                    if i == 0 { p.move(to: pt) } else { p.addLine(to: pt) }
                }
                ctx.stroke(p, with: .color(col), lineWidth: 1)
            }
        }
    }
}

struct Adjustments: View {
    let m: Model
    @Bindable var ui: UI
    private let groups = ["Light", "Colour", "Detail", "Effects", "Geometry", "Optics"]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Adjustments").font(.system(size: 11, weight: .semibold)).foregroundStyle(Color.muted)
                Spacer()
                IconButton(symbol: "slider.horizontal.3", label: "Panel menu")
            }
            .padding(.leading, 10).padding(.trailing, 6).padding(.vertical, 4)
            .overlay(alignment: .bottom) { Rectangle().fill(Color.line).frame(height: 1) }
            ForEach(groups, id: \.self) { g in
                DisclosureGroup(isExpanded: Binding(
                    get: { ui.groups.contains(g) },
                    set: { if $0 { ui.groups.insert(g) } else { ui.groups.remove(g) } })) {
                    // ponytail: every control shown (the app's "Show everything"); no front/More split.
                    VStack(alignment: .leading, spacing: 2) { GroupBody(m: m, ui: ui, group: g) }
                        .padding(.bottom, 8).padding(.leading, -18)
                } label: {
                    Text(g).font(.system(size: 14, weight: .semibold))
                }
                .padding(.horizontal, 10).padding(.vertical, 8)
                .overlay(alignment: .bottom) { Rectangle().fill(Color.line).frame(height: 1) }
            }
        }
    }
}

struct GroupBody: View {
    let m: Model
    @Bindable var ui: UI
    let group: String

    var body: some View {
        switch group {
        case "Light":
            row { Button("Auto") {}.controlSize(.regular) }  // ponytail: inert
            sliders("Light")
            sub("Tone curve")
            // ponytail: the tone curve is a static graph (identity line); editing points is out of scope.
            Canvas { ctx, s in
                var g = Path()
                for i in 1..<3 {
                    let x = s.width * Double(i) / 3
                    g.move(to: CGPoint(x: x, y: 0)); g.addLine(to: CGPoint(x: x, y: s.height))
                    g.move(to: CGPoint(x: 0, y: x)); g.addLine(to: CGPoint(x: s.width, y: x))
                }
                ctx.stroke(g, with: .color(.line), lineWidth: 1)
                var d = Path(); d.move(to: CGPoint(x: 0, y: s.height)); d.addLine(to: CGPoint(x: s.width, y: 0))
                ctx.stroke(d, with: .color(.text), lineWidth: 2)
            }
            .aspectRatio(1, contentMode: .fit)
            .background(Color.bg, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.line))
            .padding(.horizontal, 10)
        case "Colour":
            sliders("Colour")
            row {
                Text("White balance").foregroundStyle(Color.muted)
                Spacer()
                Picker("", selection: Binding(get: { m.edit.wb }, set: { m.edit.wb = $0; m.commit("White balance") })) {
                    ForEach(["as_shot", "daylight", "cloudy", "shade", "tungsten", "fluorescent", "flash"], id: \.self) {
                        Text($0 == "as_shot" ? "As shot" : $0.capitalized).tag($0)
                    }
                }
                .labelsHidden().controlSize(.small).fixedSize()
            }
            row { Button("White balance picker") { ui.wbPick.toggle() }.controlSize(.small) }
            sub("HSL")
            Picker("", selection: $ui.hslTab) {
                Text("Hue").tag("hue"); Text("Saturation").tag("saturation"); Text("Luminance").tag("luminance")
            }
            .pickerStyle(.segmented).labelsHidden().controlSize(.small).padding(.horizontal, 10)
            ForEach(m.edit.section("Colour/HSL").filter { $0.label.hasSuffix(ui.hslTab) }) { SliderRow(m: m, c: $0) }
            sub("Split toning")
            sliders("Colour/Split toning")
            switchRow("Black and white", m.edit.mono) { m.edit.mono = $0; m.commit("Black and white") }
        case "Detail", "Effects":
            sliders(group)
        case "Geometry":
            row { Button("Crop") {}.controlSize(.small) }  // ponytail: crop out of scope
            row {
                Text("Rotate").foregroundStyle(Color.muted)
                Spacer()
                Button("Rotate left") { m.rotate(-90) }.controlSize(.small)
                Button("Rotate right") { m.rotate(90) }.controlSize(.small)
            }
            sliders("Geometry")
            switchRow("Flip horizontal", m.edit.flipH) { m.edit.flipH = $0; m.commit("Flip horizontal") }
            switchRow("Flip vertical", m.edit.flipV) { m.edit.flipV = $0; m.commit("Flip vertical") }
        default:
            switchRow("Distortion correction", m.edit.distortion) { m.edit.distortion = $0; m.commit("Distortion correction") }
        }
    }

    private func sliders(_ s: String) -> some View {
        ForEach(m.edit.section(s)) { SliderRow(m: m, c: $0) }
    }

    private func row<C: View>(@ViewBuilder _ c: () -> C) -> some View {
        HStack(spacing: 8) { c() }.padding(.horizontal, 10).frame(minHeight: 24)
    }

    private func sub(_ t: String) -> some View {
        Text(t).font(.system(size: 11)).foregroundStyle(Color.muted).padding(.horizontal, 10).padding(.top, 6)
    }

    private func switchRow(_ label: String, _ on: Bool, _ set: @escaping (Bool) -> Void) -> some View {
        row {
            Text(label).foregroundStyle(Color.muted)
            Spacer()
            Toggle("", isOn: Binding(get: { on }, set: set)).toggleStyle(.switch).controlSize(.mini)
                .labelsHidden().tint(Color.accent)
        }
    }
}

/// 78 | slider | 46 grid. Native Slider (no zero-anchored fill: ponytail, the native track fills from min).
struct SliderRow: View {
    let m: Model
    @Bindable var c: Ctl

    var body: some View {
        HStack(spacing: 6) {
            Text(c.label).foregroundStyle(Color.muted).lineLimit(1).truncationMode(.tail)
                .frame(width: 78, alignment: .leading)
            Slider(value: Binding(get: { c.value }, set: { m.changed(c, $0) }), in: c.min...c.max) { m.dragging(c, $0) }
                .controlSize(.small).tint(Color.accent)
            TextField("", value: Binding(get: { c.value }, set: { m.changed(c, $0); m.commit(c.label) }),
                      format: .number.precision(.fractionLength(c.decimals)))
                .textFieldStyle(.plain).multilineTextAlignment(.trailing).monospacedDigit()
                .frame(width: 46, height: 24)
        }
        .frame(height: 24)
        .padding(.horizontal, 10)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
            if c.key == "basic.exposure_ev" { Vis.rects["exposure"] = $0 }
        }
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { m.reset(c) }
    }
}

struct HistoryFold: View {
    let m: Model
    @Bindable var ui: UI
    let history: History
    var body: some View {
        DisclosureGroup(isExpanded: $ui.historyOpen) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(history.entries.reversed()) { e in
                    HStack {
                        Text((e.id == history.cursor ? "● " : "") + e.label).lineLimit(1)
                        Spacer()
                        Text(e.at, style: .time).font(.system(size: 11)).foregroundStyle(Color.muted)
                    }
                    .padding(.horizontal, 8).frame(height: 28)
                }
            }
        } label: {
            Text("History").font(.system(size: 14, weight: .semibold))
        }
        .padding(.horizontal, 10).padding(.vertical, 8)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.line).frame(height: 1) }
    }
}

// MARK: - filmstrip and footer

struct Filmstrip: View {
    let m: Model
    @Bindable var lib: Lib

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 4) {
                ForEach(lib.items) { item in
                    Tile(item: item, lib: lib, active: lib.active == item.id).id(item.id)
                        .onTapGesture { m.select(item.id) }
                }
            }
            .padding(.horizontal, 8).padding(.vertical, 6)
        }
        .scrollPosition($lib.stripPos)
        .onScrollGeometryChange(for: [CGFloat].self) { [$0.contentOffset.x, $0.containerSize.width, $0.contentSize.width] } action: {
            Vis.stripX = $1[0]; Vis.stripW = $1[1]; Vis.stripContentW = $1[2]
        }
        .frame(height: 84)
        .background(Color.surface)
        .chrome(Rectangle())
        .overlay(alignment: .top) { Rectangle().fill(Color.line).frame(height: 1) }
    }
}

struct Tile: View {
    let item: Item
    let lib: Lib
    let active: Bool
    @State private var img: CGImage?

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            Color.surround
            if let img { Image(decorative: img, scale: 2).resizable().scaledToFit() }
            Text(item.kind == "raw" ? "RAW" : item.kind.uppercased())
                .font(.system(size: 10)).padding(.horizontal, 4).frame(height: 16)
                .background(Color.bg, in: RoundedRectangle(cornerRadius: 2)).padding(2)
        }
        .frame(width: 96)
        .clipShape(RoundedRectangle(cornerRadius: 2))
        .overlay(RoundedRectangle(cornerRadius: 3).stroke(active ? Color.info : .clear, lineWidth: 2).padding(-1))
        .task(id: item.id) {
            // The path comes over the library pipe; the pixels are read from the file here.
            guard let t = await lib.thumb(item), !Task.isCancelled else { return }
            img = await Thumbs.load(t, px: 192)
        }
    }
}

struct Footer: View {
    let m: Model
    let stats: StatsText
    let lib: Lib
    var body: some View {
        HStack(spacing: 16) {
            Text("Drag a slider; double-click a row resets it").foregroundStyle(Color.muted)
            if !stats.notice.isEmpty || !lib.status.isEmpty {
                Text(lib.status.isEmpty ? stats.notice : lib.status).foregroundStyle(Color.danger).lineLimit(1)
            }
            Spacer()
            Text("\(lib.items.indices.contains(lib.active) ? lib.items[lib.active].name : "–") · \(lib.items.count) photos")
                .foregroundStyle(Color.muted)
            Text(stats.text).monospacedDigit().foregroundStyle(Color.muted).lineLimit(1)
        }
        .font(.system(size: 11))
        .padding(.horizontal, 10)
        .frame(height: 22)
        .background(Color.surface)
        .chrome(Rectangle())
        .overlay(alignment: .top) { Rectangle().fill(Color.line).frame(height: 1) }
    }
}
