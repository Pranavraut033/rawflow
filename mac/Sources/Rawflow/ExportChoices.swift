// SPDX-License-Identifier: GPL-3.0-or-later
// The Export page's presets and its "Change" box (S15 §5.2 "Export presets", "The export choices"). What is allowed is
// the core's; an error shows by its control.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import enum RawflowProtocol.ExportFormat
import enum RawflowProtocol.MetadataMode
import enum RawflowProtocol.Scope
import struct RawflowProtocol.ExportPreset
import SwiftUI

/// The export presets as buttons. A changed one says so; its place is kept, so nothing moves.
struct ExportPresetButtons: View {
    let model: ExportModel
    let tokens: Tokens

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 124), spacing: Scale.Space.s)], spacing: Scale.Space.s) {
            ForEach(model.presets, id: \.name) { preset in
                let on = model.presetName == preset.name
                let changed = on && model.changed
                Button { model.use(preset) } label: {
                    Text(verbatim: preset.name + (changed ? ", changed" : "")).frame(maxWidth: .infinity)
                }
                .kitButton(.chip(on: on), tokens)
                .accessibilityAddTraits(on ? .isSelected : [])
                .help(Text(verbatim: (changed ? "Go back to " : "Use ") + Self.sets(preset)))
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Export presets")
    }

    /// Everything a preset sets, so a location or folder of its own is no surprise.
    private static func sets(_ p: ExportPreset) -> String {
        var parts = [p.format.word]
        if p.format == .jpeg { parts.append("quality \(p.quality)") }
        if case .longEdge(let edge) = p.resize { parts.append("\(edge) px") } else { parts.append("full size") }
        switch p.format == .jpeg ? p.metadata : nil {  // other files hold neither
        case .all?: parts.append("location kept")
        case .noGps?: parts.append("location left out")
        case MetadataMode.none?: parts.append("camera info and location left out")
        case nil: break
        }
        if let dest = p.dest { parts.append("to \(BackupWords.place(dest))") }
        return "\"\(p.name)\": \(parts.joined(separator: ", "))"
    }
}

struct ExportChoices: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var more = false
    @State private var nameFocus = false
    @State private var edgeFocus = false
    @State private var keeping = false
    @Environment(\.uiPolicy) private var policy

    private var model: ExportModel { app.export }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            size
            fileType
            if model.format == .jpeg { quality.transition(policy.fade) }
            Divider()
            location
            folder
            Divider()
            field("Photos", "scope") {
                tabs("Photos", [Scope.pending, .all], bind(\.scope, "scope")) {
                    $0 == .all ? "All" : "Only what changed"
                } help: {
                    $0 == .all ? "Export every photo again" : "Skip photos already exported with these settings"
                }
            }
            field(nil, "every_version") {
                row("square.on.square", "Every version", "Each other version of a photo becomes a file of its own") {
                    toggle("Every version", bind(\.everyVersion, "every_version"))
                }
            }
            Divider()
            unfold
            if more || hiddenError { moreFields.transition(startedByPointer ? policy.fade : .identity) }
            ownPresets
        }
        .boxed(tokens)
        // The whole box, so the rows below an error glide with it.
        .motion(.standard, value: model.errors)
        .motion(.standard, value: model.format)
    }

    // MARK: Size

    private struct SizeCard: Identifiable {
        let name: String
        let edge: Int?
        let pixels: String
        let use: String
        /// The picture's width, relative to the others.
        let width: CGFloat
        var id: String { name }
    }

    private static let sizes = [
        SizeCard(name: "Small", edge: 2048, pixels: "2048 px", use: "for messages", width: 20),
        SizeCard(name: "Medium", edge: 4096, pixels: "4096 px", use: "for screens", width: 38),
        SizeCard(name: "Full", edge: nil, pixels: "every pixel", use: "for prints", width: 58),
    ]

    private var size: some View {
        field("Size", "resize") {
            HStack(spacing: Scale.Space.s) { ForEach(Self.sizes) { sizeCard($0) } }
            HStack(spacing: Scale.Space.s) {
                Text("Or your own longer side").muted(tokens)
                KitField(
                    placeholder: "Pixels", text: customEdge, focus: $edgeFocus, spoken: "Longer side in pixels", tokens: tokens
                )
                .frame(width: 72)
                .onSubmit { if model.useEdge { model.commit("resize") } }
                .onChange(of: edgeFocus) { if !edgeFocus && model.useEdge { model.commit("resize") } }
                Text("px").muted(tokens)
            }
        }
    }

    /// Typing a length chooses it; with the full size the field is empty.
    private var customEdge: Binding<String> {
        Binding(
            get: { model.useEdge ? model.edgeDraft : "" },
            set: {
                guard $0 != (model.useEdge ? model.edgeDraft : "") else { return }
                (model.edgeDraft, model.useEdge) = ($0, true)
            })
    }

    private func sizeCard(_ card: SizeCard) -> some View {
        let on = card.edge.map { model.useEdge && model.edgeDraft == String($0) } ?? !model.useEdge
        return Button { model.setEdge(card.edge) } label: {
            VStack(spacing: Scale.Space.xs) {
                Group {
                    if let image = model.edited(0) {
                        Image(nsImage: image).resizable().aspectRatio(contentMode: .fit)
                    } else {
                        Rectangle().fill(tokens(Matter.film)).aspectRatio(3 / 2, contentMode: .fit)
                    }
                }
                .padding(2).background(tokens(Matter.paper))
                .frame(width: card.width, height: card.width)
                .shadow(color: .black.opacity(0.3), radius: 1, y: 1)
                .frame(height: 58, alignment: .bottom)
                .accessibilityHidden(true)
                Text(verbatim: card.name).fontWeight(.semibold)
                VStack(spacing: 0) {
                    Text(verbatim: card.pixels)
                    Text(verbatim: card.use)
                }
                .font(.scale(.caption)).muted(tokens)
            }
            .padding(Scale.Space.s)
            .frame(maxWidth: .infinity)
            .contentShape(.rect)
            .picked(on, tokens, grows: startedByPointer)
        }
        .kitButton(.tile, tokens)
        .tileRing(tokens)
        .accessibilityLabel(Text(verbatim: "\(card.name), \(card.pixels), \(card.use)"))
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    // MARK: File type and quality

    private var fileType: some View {
        field("File type", "format") {
            tabs("File type", [ExportFormat.jpeg, .tiff16, .png16], bind(\.format, "format"), title: \.word) {
                "Save as \($0.word)"
            }
            caption(model.format.use)
        }
    }

    /// Where each named part of the slider begins.
    private static let parts: [(from: Int, name: String)] = [(1, "Smallest file"), (70, "Good"), (85, "High"), (95, "Best")]
    private var part: Int { Self.parts.lastIndex { $0.from <= model.quality } ?? 0 }

    private var quality: some View {
        field(nil, "quality") {
            HStack {
                SectionLabel("Quality", tokens)
                Spacer()
                Text(verbatim: "\(model.quality)").font(.scale(.label)).monospacedDigit()
            }
            KitSlider(
                value: Double(model.quality), range: 1...100, label: "Quality", tokens: tokens,
                set: { model.quality = Int($0.rounded()) }, onEditingChanged: { if !$0 { model.commit("quality") } }
            )
            .accessibilityValue(Text(verbatim: "\(model.quality), \(Self.parts[part].name)"))
            .accessibilityAdjustableAction { way in
                model.quality = min(100, max(1, model.quality + (way == .increment ? 1 : -1)))
                model.commit("quality")
            }
            .onKeyPress(keys: [.leftArrow, .rightArrow], phases: .all) { press in
                if press.phase == .up {
                    model.commit("quality")
                } else {
                    let step = press.modifiers.contains(.shift) ? 10 : 1
                    model.quality = min(100, max(1, model.quality + (press.key == .leftArrow ? -step : step)))
                }
                return .handled
            }
            GeometryReader { geo in
                let track = SliderTrack(range: 1...100, width: geo.size.width)
                ForEach(Self.parts.indices, id: \.self) { i in
                    let last = i == Self.parts.count - 1
                    let from = track.x(of: Double(Self.parts[i].from))
                    Rectangle().fill(tokens(.line)).frame(width: 1, height: Scale.Space.xs).offset(x: from)
                    Text(verbatim: Self.parts[i].name)
                        .fontWeight(i == part ? .semibold : .regular)
                        .foregroundStyle(tokens(i == part ? .text : .muted))
                        .fixedSize()
                        // The last part is narrower than its name, so the name ends at the track's end.
                        .frame(width: last ? geo.size.width : nil, alignment: .trailing)
                        .offset(x: last ? 0 : i == 0 ? 0 : from, y: Scale.Space.xs)
                }
            }
            .font(.scale(.caption))
            .frame(height: 20)
            .accessibilityHidden(true)
        }
    }

    // MARK: Location and folder

    private var location: some View {
        field(nil, "metadata") {
            row("mappin.and.ellipse", "Location", whereabouts) {
                toggle("Location", choice(\.metadata, "metadata", isOn: { $0 == .all }, on: .all, off: .noGps))
                    .disabled(model.format != .jpeg)
            }
        }
    }

    private static let onlyJpeg = "Left out: only JPEG files can hold it"

    private var whereabouts: String {
        guard model.format == .jpeg else { return Self.onlyJpeg }
        return switch model.metadata {
        case .all: "Kept: the files say where each photo was taken"
        case .noGps: "Left out: nobody can see where you were"
        case .none: "Left out, with everything about the camera"
        }
    }

    private var folder: some View {
        field(nil, "dest") {
            row("folder", "Folder", model.dest.map { BackupWords.place($0) } ?? "No folder chosen", help: model.dest) {
                Menu {
                    ForEach(model.recent, id: \.self) { path in
                        Button { model.use(folder: path) } label: { Text(verbatim: BackupWords.place(path)) }
                    }
                    if !model.recent.isEmpty { Divider() }
                    Button("Choose…") { model.choose() }
                } label: {
                    HStack(spacing: Scale.Space.xs) {
                        Text("Change folder")
                        Image(systemName: "chevron.up.chevron.down").accessibilityHidden(true)
                    }
                }
                .menuStyle(.button).menuIndicator(.hidden).kitButton(.secondary, tokens).fixedSize()
                .help("Choose the folder the photos are exported to")
            }
        }
    }

    // MARK: More options

    private var unfold: some View {
        Button {
            policy.easeIfClicked(more ? .exit : .unfold) { more.toggle() }
        } label: {
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: "chevron.right").rotationEffect(.degrees(more || hiddenError ? 90 : 0)).accessibilityHidden(true)
                Text("More options")
            }
        }
        .kitButton(.link, tokens)
        .help("File names, camera info, Google Photos and speed")
        .accessibilityValue(more || hiddenError ? "Open" : "Closed")
    }

    /// An error in the folded options unfolds them, so the marked setting is always on screen.
    private var hiddenError: Bool { ["name", "jobs"].contains { !(model.errors[$0] ?? "").isEmpty } }

    private var moreFields: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            field("File names", "name") {
                KitField(placeholder: "File names", text: Bindable(model).name, focus: $nameFocus, tokens: tokens)
                    .onSubmit { model.commit("name") }
                    .onChange(of: nameFocus) { if !nameFocus { model.commit("name") } }
                    .help("The pattern each exported file is named by")
                caption("Use {name}, {date}, {seq}, {preset}.")
            }
            row(
                "camera", "Camera info",
                model.format != .jpeg ? Self.onlyJpeg
                    : model.metadata == MetadataMode.none ? "Left out, and the location with it" : "Kept: camera, lens and settings"
            ) {
                toggle("Camera info", choice(\.metadata, "metadata", isOn: { $0 != MetadataMode.none }, on: .noGps, off: MetadataMode.none))
                    .disabled(model.format != .jpeg)
            }
            field("Google Photos", "google_photos") { googlePhotos }
            field("Speed", "jobs") {
                Picker("Speed", selection: bind(\.jobs, "jobs")) {
                    ForEach(1...8, id: \.self) { Text("\($0) at a time").tag($0) }
                }
                .labelsHidden()
                .help("More photos at a time is faster and uses more memory")
            }
        }
    }

    @ViewBuilder private var googlePhotos: some View {
        let cloud = app.cloud
        if cloud.photos.isEmpty {
            Button("Connect Google Photos…") { app.openSettings(.googlePhotos) }.kitButton(.link, tokens)
                .help("Sign in under Cloud accounts in Settings, to add exported JPEGs to an album")
        } else {
            Toggle(
                "Add to an album",
                isOn: Binding(get: { cloud.album != nil }, set: { cloud.use($0 ? cloud.photos.first?.name : nil) })
            )
            .toggleStyle(.switch).controlSize(.mini)
            .help("Upload each export to an album in Google Photos")
            if cloud.album != nil {
                if cloud.photos.count > 1 {
                    Picker("Account", selection: Binding(get: { cloud.album }, set: { cloud.use($0) })) {
                        ForEach(cloud.photos, id: \.name) { Text(verbatim: $0.name).tag(Optional($0.name)) }
                    }
                }
                KitField(placeholder: "Album", text: Bindable(model).album, spoken: "Album name", tokens: tokens)
                    .help("A new album is made. Google does not let rawflow add to albums you made yourself.")
            }
            caption(model.format == .jpeg ? "Uploaded after the export. This is not a backup." : "Only JPEG exports are uploaded.")
        }
    }

    // MARK: Own presets

    /// Last in the box, so nothing moves when it comes and goes. A built-in preset holds no location or folder, so with one the
    /// choices can be saved too.
    @ViewBuilder private var ownPresets: some View {
        let own = model.presets.first { $0.name == model.presetName && !$0.builtIn }
        if model.known != nil {
            Divider()
            if own == nil || model.changed {
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    SectionLabel("Save as a preset", tokens)
                    HStack(spacing: Scale.Space.s) {
                        KitField(
                            placeholder: "Name, such as Family album", text: Bindable(model).presetDraft, spoken: "Preset name",
                            tokens: tokens
                        )
                        .onSubmit(keep)
                        .onChange(of: model.presetDraft) { model.errors["preset"] = nil }
                        .shake(trigger: model.tries["preset"] ?? 0)
                        Button("Save", action: keep).kitButton(.secondary, tokens, busy: keeping)
                            .help("Keep these choices, with location and folder, under this name")
                    }
                    ErrorSlot(text: model.errors["preset"], tokens: tokens)
                }
            }
            if let own {
                Button { model.dropPreset(own) } label: { Text(verbatim: "Remove the preset \"\(own.name)\"") }
                    .kitButton(.link, tokens)
                    .help("Exported files stay where they are")
            }
        }
    }

    private func keep() {
        guard !keeping else { return }
        keeping = true
        Task {
            await model.keepPreset()
            keeping = false
        }
    }

    // MARK: Pieces

    private func caption(_ text: String) -> some View {
        Text(verbatim: text).font(.scale(.caption)).muted(tokens)
    }

    private func toggle(_ name: String, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) { Text(verbatim: name) }.labelsHidden().toggleStyle(.switch).controlSize(.small)
            .frame(minHeight: UIPolicy.minimumTarget)
    }

    /// An icon, a name, what the choice does, and its control on the right.
    private func row<Control: View>(
        _ symbol: String, _ name: String, _ what: String, help: String? = nil, @ViewBuilder _ control: () -> Control
    ) -> some View {
        HStack(spacing: Scale.Space.m) {
            Image(systemName: symbol).muted(tokens).frame(width: Scale.Space.l).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: name).fontWeight(.semibold)
                caption(what).lineLimit(1).truncationMode(.middle).help(Text(verbatim: help ?? what))
            }
            Spacer(minLength: 0)
            control()
        }
    }

    private func tabs<T: Hashable>(
        _ label: String, _ items: [T], _ selection: Binding<T>, title: @escaping (T) -> String,
        help: @escaping (T) -> String
    ) -> some View {
        // A click on the tab that is on already saves nothing.
        let changed = Binding(
            get: { selection.wrappedValue }, set: { if $0 != selection.wrappedValue { selection.wrappedValue = $0 } })
        return SlidingTabs(items: items, selection: changed, look: .pill, tokens: tokens, help: help, title: title)
            .accessibilityLabel(Text(verbatim: label))
    }

    /// A labelled control with its error under it; a refused value shakes the control.
    private func field<Content: View>(_ label: String?, _ key: String, @ViewBuilder _ content: () -> Content) -> some View {
        let error = model.errors[key].flatMap { $0.isEmpty ? nil : $0 }
        return VStack(alignment: .leading, spacing: Scale.Space.xs) {
            if let label { SectionLabel(label, tokens) }
            VStack(alignment: .leading, spacing: Scale.Space.s) { content() }
                .shake(trigger: model.tries[key] ?? 0)
            if let error { NoticeLine(.error, error, tokens).transition(policy.fade) }
        }
    }

    /// A control that saves the form when it changes.
    private func bind<T>(_ path: ReferenceWritableKeyPath<ExportModel, T>, _ field: String) -> Binding<T> {
        Binding(
            get: { model[keyPath: path] },
            set: {
                model[keyPath: path] = $0
                model.commit(field)
            })
    }

    /// A switch for two values of a choice that has more.
    private func choice<T>(
        _ path: ReferenceWritableKeyPath<ExportModel, T>, _ field: String, isOn: @escaping (T) -> Bool, on: T, off: T
    ) -> Binding<Bool> {
        let value = bind(path, field)
        return Binding(get: { isOn(value.wrappedValue) }, set: { value.wrappedValue = $0 ? on : off })
    }
}

extension ExportFormat {
    var word: String {
        switch self {
        case .jpeg: "JPEG"
        case .tiff16: "TIFF"
        case .png16: "PNG"
        }
    }

    fileprivate var use: String {
        switch self {
        case .jpeg: "Small files that open everywhere."
        case .tiff16: "Large 16-bit files, for more editing or printing."
        case .png16: "Large 16-bit files without loss."
        }
    }
}
