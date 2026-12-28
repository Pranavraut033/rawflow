// SPDX-License-Identifier: GPL-3.0-or-later
// The Export view (S10 §2.7.5), the content of the Tauri `views/Export.tsx`: the settings on the left, the plan,
// the progress and the result on the right. The common choices come first; the rest is folded. Text from data uses
// `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.ExportReport
import enum RawflowProtocol.ExportFormat
import enum RawflowProtocol.MetadataMode
import enum RawflowProtocol.Scope
import struct RawflowProtocol.TripStatusReq
import SwiftUI

struct ExportView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var nameFocus = false
    @State private var edgeFocus = false
    @State private var more = false
    @State private var stale = LoadPhase.Stage.hidden
    @Environment(\.uiPolicy) private var policy

    private var model: ExportModel { app.export }

    var body: some View {
        HStack(spacing: 0) {
            ScrollView { form.padding(Scale.Space.l) }
                .frame(width: 340)
                .background(tokens(.surface))
            Divider().overlay(Rectangle().fill(tokens(.line)))
            ZStack { result }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .motion(.standard, value: model.run.step)
                .background(tokens(.bg))
        }
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .tint(tokens(.accent))
        .task { await model.load() }
        .task { await app.cloud.load() }
        .onChange(of: app.exportItems.map(\.key)) { model.replan() }
        .sheet(item: Bindable(model).sheet) { sheet in
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                PageTitle(sheet.title, tokens)
                ScrollView {
                    VStack(alignment: .leading, spacing: Scale.Space.xs) {
                        ForEach(Array(sheet.lines.enumerated()), id: \.offset) { Text(verbatim: $0.element) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(height: 200)
                HStack {
                    Spacer()
                    Button("Close") { model.sheet = nil }.kitButton(.secondary, tokens)
                        .keyboardShortcut(.defaultAction)
                }
            }
            .sheetPage(tokens)
        }
    }

    // MARK: Settings

    private var form: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Export", tokens)
            fields.disabled(model.failed != nil).loading(model.reading, label: "Reading your export settings…") {
                VStack(alignment: .leading, spacing: Scale.Space.l) {
                    ForEach(0..<5, id: \.self) { _ in
                        VStack(alignment: .leading, spacing: Scale.Space.xs) {
                            Skeleton(tokens: tokens).frame(width: 60, height: Scale.Text.caption.rawValue)
                            Skeleton(tokens: tokens).frame(height: UIPolicy.minimumTarget)
                        }
                    }
                }
            }
        }
    }

    private var fields: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            field("Folder", "dest") {
                HStack(spacing: Scale.Space.s) {
                    Text(verbatim: model.dest ?? "No folder chosen")
                        .foregroundStyle(model.dest == nil ? tokens(.muted) : tokens(.text))
                        .lineLimit(1).truncationMode(.head)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .help(Text(verbatim: model.dest ?? ""))
                    Button("Choose…") { model.choose() }.kitButton(.secondary, tokens)
                        .help("Choose the folder the photos are exported to")
                }
            }
            field("Photos", "scope") {
                tabs("Photos", [Scope.pending, .all], bind(\.scope, "scope")) {
                    $0 == .all ? "All" : "Only what changed"
                } help: {
                    $0 == .all ? "Export every photo again" : "Skip photos already exported with these settings"
                }
            }
            field("Versions", "every_version") {
                Toggle("Export every version", isOn: bind(\.everyVersion, "every_version"))
                    .toggleStyle(.switch).controlSize(.mini)
                    .help("Also export the versions of a photo that are not open")
                if app.learningMode { caption("Each other version is its own file, with the version's name after the photo's.") }
            }
            field("Format", "format") {
                tabs("Format", [ExportFormat.jpeg, .tiff16, .png16], bind(\.format, "format")) {
                    switch $0 {
                    case .jpeg: "JPEG"
                    case .tiff16: "16-bit TIFF"
                    case .png16: "16-bit PNG"
                    }
                } help: {
                    switch $0 {
                    case .jpeg: "Small files, for sharing and the web"
                    case .tiff16: "Large files, for more editing or printing"
                    case .png16: "Large files without loss"
                    }
                }
            }
            field("Quality \(model.quality)", "quality") {
                Slider(
                    value: Binding(get: { Double(model.quality) }, set: { model.quality = Int($0) }), in: 1...100, step: 1
                ) { editing in
                    if !editing { model.commit("quality") }
                }
                .labelsHidden()
                .disabled(model.format != .jpeg)
                .help("Higher looks better and makes larger files")
                caption("Quality applies to JPEG only.")
            }
            field("Size", "resize") {
                HStack(spacing: Scale.Space.s) {
                    tabs("Size", [false, true], bind(\.useEdge, "resize")) {
                        $0 ? "Long edge" : "Original"
                    } help: {
                        $0 ? "Shrink photos so the longer side has this many pixels" : "Keep the full size"
                    }
                    // Always in its place, so the form does not move.
                    HStack(spacing: Scale.Space.xs) {
                        KitField(
                            placeholder: "Pixels", text: Bindable(model).edgeDraft, focus: $edgeFocus,
                            spoken: "Long edge in pixels", tokens: tokens)
                            .frame(width: 64)
                            .onSubmit { model.commit("resize") }
                            .onChange(of: edgeFocus) { if !edgeFocus && model.useEdge { model.commit("resize") } }
                            .help("The longer side, in pixels")
                        Text("px").foregroundStyle(tokens(.muted))
                    }
                    .opacity(model.useEdge ? 1 : 0)
                    .disabled(!model.useEdge)
                    .accessibilityHidden(!model.useEdge)
                    .motion(model.useEdge ? .standard : .exit, value: model.useEdge)
                }
            }
            field("Google Photos", "google_photos") { googlePhotos }
            Button {
                policy.easeIfClicked(more ? .exit : .standard) { more.toggle() }
            } label: {
                HStack(spacing: Scale.Space.xs) {
                    Image(systemName: "chevron.right").rotationEffect(.degrees(more || hiddenError ? 90 : 0)).accessibilityHidden(true)
                    Text("More options")
                }
            }
            .kitButton(.link, tokens)
            .help("File names, metadata and speed")
            .accessibilityValue(more || hiddenError ? "Open" : "Closed")
            if more || hiddenError { moreFields.transition(startedByPointer ? policy.fade : .identity) }
        }
        // The whole column, so the rows below an error glide with it.
        .motion(.standard, value: model.errors)
    }

    @ViewBuilder private var googlePhotos: some View {
        let cloud = app.cloud
        if cloud.photos.isEmpty {
            Button("Connect Google Photos…") { app.openSettings(.googlePhotos) }.kitButton(.link, tokens)
                .help("Sign in under Accounts in Settings, to add exported JPEGs to an album")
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

    /// An error in the folded options unfolds them, so the marked setting is always on screen.
    private var hiddenError: Bool {
        ["name", "metadata", "jobs"].contains { !(model.errors[$0] ?? "").isEmpty }
    }

    private var moreFields: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            field("File names", "name") {
                KitField(placeholder: "File names", text: Bindable(model).name, focus: $nameFocus, tokens: tokens)
                    .onSubmit { model.commit("name") }
                    .onChange(of: nameFocus) { if !nameFocus { model.commit("name") } }
                    .help("The pattern each exported file is named by")
                caption("Use {name}, {date}, {seq}, {preset}.")
            }
            field("Metadata", "metadata") {
                Picker("Metadata", selection: bind(\.metadata, "metadata")) {
                    Text("Keep camera info and location").tag(MetadataMode.all)
                    Text("Keep camera info, drop location").tag(MetadataMode.noGps)
                    Text("Drop all").tag(MetadataMode.none)
                }
                .labelsHidden()
                .help("What the exported files say about the camera and the place")
            }
            field("Speed", "jobs") {
                Picker("Speed", selection: bind(\.jobs, "jobs")) {
                    ForEach(1...8, id: \.self) { Text("\($0) at a time").tag($0) }
                }
                .labelsHidden()
                .help("More photos at a time is faster and uses more memory")
            }
        }
    }

    private func caption(_ text: String) -> some View {
        Text(verbatim: text).font(.scale(.caption)).foregroundStyle(tokens(.muted))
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
    private func field<Content: View>(_ label: String, _ key: String, @ViewBuilder _ content: () -> Content) -> some View {
        let error = model.errors[key].flatMap { $0.isEmpty ? nil : $0 }
        return VStack(alignment: .leading, spacing: Scale.Space.xs) {
            SectionLabel(label, tokens)
            VStack(alignment: .leading, spacing: Scale.Space.xs) { content() }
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

    // MARK: Plan, progress and result

    @ViewBuilder private var result: some View {
        switch model.run {
        case .idle:
            ZStack { planned }
                .loading(model.reading || model.plan.isChecking, label: "Checking what to export…") {
                    pane { SkeletonCard(tokens: tokens, lines: 3) }
                }
                .transition(policy.fade)
        case .running:
            pane {
                RunningLine(
                    app: app, tokens: tokens, label: "Exporting…", unit: model.ranFiles ? " files" : " photos", file: true, job: model.jobId,
                    stopping: model.cancelling, cancel: model.cancel)
            }.transition(policy.fade)
        case .done(let report, let names):
            pane { done(report, names) }.transition(policy.fade)
        case .failed(let why):
            StateCard(tokens: tokens) {
                StateMessage(
                    tokens: tokens, icon: "xmark.octagon", iconToken: .danger, title: "The export stopped", message: why,
                    action: KitAction("Try again") { model.retry() })
                Button("Back to the plan") { model.again() }.kitButton(.secondary, tokens)
                    .help("Check the photos again without exporting")
            }
            .transition(policy.fade)
        }
    }

    /// The right side's place for a card, at the top left.
    private func pane<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        ScrollView {
            content()
                .frame(maxWidth: 560, alignment: .leading)
                .frame(maxWidth: .infinity, alignment: .topLeading)
                .padding(Scale.Space.xl)
        }
    }

    private var readyPlan: (items: [String], skipped: [String], unchanged: Int)? {
        guard case .ready(let p) = model.plan else { return nil }
        let skipped = p.skipped.map { pair -> String in
            guard pair.count == 2, case .string(let why) = pair[1] else { return "" }
            return "\(model.nameOf(pair[0])): \(ExportModel.reason(why))"
        }
        return (
            p.items.map { ExportModel.base($0.targetPath) }, skipped, ExportModel.unchanged(p, of: app.exportItems.count)
        )
    }

    private var count: Int { readyPlan?.items.count ?? 0 }
    private var canRun: Bool { count > 0 && !model.errors.values.contains { !$0.isEmpty } }

    @ViewBuilder private var planned: some View {
        if let failed = model.failed {
            StateCard(
                tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                title: "Your export settings could not be read", message: failed,
                action: KitAction("Try again") { Task { await model.load() } })
        } else if app.exportItems.isEmpty {
            StateCard(
                tokens: tokens, icon: "photo.on.rectangle", title: "No photos to export",
                message: "Choose photos in Library, then come back here.",
                action: KitAction("Go to Library") { app.go(.library) })
        } else if model.dest == nil {
            StateCard(
                tokens: tokens, icon: "folder", title: "No folder chosen",
                message: "Choose where the exported photos go.", action: KitAction("Choose folder…") { model.choose() })
        } else if case .error(let why) = model.plan {
            StateCard(
                tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger, title: "The photos could not be checked",
                message: why, action: KitAction("Try again") { model.replan() })
        } else if let ready = readyPlan {
            if ready.items.isEmpty && ready.skipped.isEmpty {
                StateCard(tokens: tokens) {
                    StateMessage(
                        tokens: tokens, icon: "checkmark.circle", iconToken: .muted, title: "Nothing new to export",
                        message: "These photos are already exported with these settings. Set Photos to All to export them again.",
                        action: KitAction("Go to Library") { app.go(.library) })
                    if app.cloud.album != nil, model.format == .jpeg, !app.cloud.uploads.contains(where: { $0.run.running }) {
                        Button { model.addExisting() } label: { Text(verbatim: "Add them to \"\(model.album)\" in Google Photos") }
                            .kitButton(.secondary, tokens)
                            .help("Upload the exported JPEGs the album does not have yet")
                    }
                    AlbumUploads(app: app, m: app.cloud, tokens: tokens)
                }
            } else {
                pane { planCard(ready.items, ready.skipped, ready.unchanged) }
            }
        } else if !model.plan.isChecking {
            StateCard(
                tokens: tokens, icon: "exclamationmark.triangle", iconToken: .warning, title: "A setting needs a change",
                message: "See the marked setting on the left.",
                action: KitAction("Check again") { model.replan() })
        }
    }

    private func planCard(_ items: [String], _ skipped: [String], _ unchanged: Int) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                Text(verbatim: "\(ExportModel.counted(items.count, files: model.inFiles)) will be exported").font(.scale(.heading))
                    .numberRoll(items.count)
                if !items.isEmpty {
                    Text(verbatim: items.prefix(3).joined(separator: ", ") + (items.count > 3 ? ", …" : ""))
                        .foregroundStyle(tokens(.muted)).lineLimit(2)
                        .help(Text(verbatim: items.prefix(20).joined(separator: "\n")))
                }
                if unchanged > 0 { NoticeLine(.info, "\(unchanged) already exported and unchanged, so skipped", tokens) }
                if !skipped.isEmpty {
                    detailsLine(
                        .warning, "\(ExportModel.counted(skipped.count, files: model.inFiles)) cannot be exported",
                        title: "Photos that will be skipped", lines: skipped)
                }
            }
            .boxed(tokens)
            // An older plan stays, dimmed, while a slow new one is read.
            .opacity(stale == .hidden ? 1 : 0.5)
            .loadStage(model.checking, $stale)
            Button { model.start() } label: { Text(verbatim: "Export \(ExportModel.counted(items.count, files: model.inFiles))") }
                .kitButton(.primary, tokens, busy: model.checking)
                .disabled(!canRun)
                .help(canRun ? "Write the photos to the folder" : items.isEmpty ? "None of these photos can be exported" : "Fix the marked setting first")
        }
    }

    private func done(_ report: ExportReport, _ names: [String: String]) -> some View {
        let written = report.written.count
        let broken = report.stopped != nil || !report.failed.isEmpty
        let title =
            report.cancelled
            ? "Export cancelled after \(ExportModel.counted(written, files: model.ranFiles))"
            : written > 0 ? "\(ExportModel.counted(written, files: model.ranFiles)) exported" : broken ? "No photos were exported" : "Nothing needed exporting"
        let good = written > 0 && !broken && !report.cancelled
        let trip = model.ranFolder.map { TripStatusReq(folder: $0, trip: nil) }
        let status = trip.flatMap(app.flow.fresh)
        let to = good ? model.dest.map { " to \(BackupWords.place($0))" } ?? "" : ""
        let left = status.map { $0.notExported > 0 ? " · \($0.notExported) not exported yet" : "" } ?? ""
        return VStack(alignment: .leading, spacing: Scale.Space.l) {
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                HStack(spacing: Scale.Space.m) {
                    if written > 0 && !report.cancelled && report.stopped == nil {
                        SuccessMark(tokens: tokens)
                    } else {
                        let kind: NoticeKind = report.cancelled || !broken ? .info : written > 0 ? .warning : .error
                        Image(systemName: kind.symbol).font(.largeTitle).foregroundStyle(tokens(kind.token))
                            .accessibilityHidden(true)
                    }
                    Text(verbatim: title + to + left).font(.scale(.heading)).fixedSize(horizontal: false, vertical: true)
                        .help(Text(verbatim: model.dest ?? ""))
                }
                if let stopped = report.stopped {
                    NoticeLine(.warning, "The export stopped early: \(ExportModel.reason(stopped)).", tokens)
                }
                if !report.failed.isEmpty {
                    detailsLine(
                        .error, "\(ExportModel.counted(report.failed.count, files: model.ranFiles)) not exported",
                        title: "Photos that were not exported",
                        lines: report.failed.map { pair in
                            "\(names[pair.first ?? ""] ?? pair.first ?? ""): \(ExportModel.reason(pair.last ?? ""))"
                        })
                }
            }
            .boxed(tokens)
            HStack(spacing: Scale.Space.s) {
                if written == 0 && broken {
                    Button("Try again") { model.retry() }.kitButton(.primary, tokens)
                        .help("Check the photos again and export them")
                } else if let status {
                    FlowButtons(app: app, status: status, afterExport: true, tokens: tokens).transition(policy.fadeIn)
                } else if let why = trip.flatMap({ app.flow.errors[$0] }) {
                    AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { app.flow.changed() })
                }
            }
            // Its place is kept while the core is asked what is next.
            .frame(minHeight: trip == nil ? 0 : KitButton.height)
            AlbumUploads(app: app, m: app.cloud, tokens: tokens)
            HStack(spacing: Scale.Space.l) {
                if let dest = model.dest {
                    Button("Open folder") { NSWorkspace.shared.open(URL(fileURLWithPath: dest)) }
                        .kitButton(trip == nil && !broken ? .primary : .link, tokens)
                        .help(Text(verbatim: dest))
                }
                Button("Export more") { model.again() }.kitButton(.link, tokens)
                    .help("Go back to the plan")
                if trip == nil { Button("Go to Library") { app.go(.library) }.kitButton(.link, tokens) }
            }
        }
        .readsTrip(app, trip)
    }

    private func detailsLine(_ kind: NoticeKind, _ text: String, title: String, lines: [String]) -> some View {
        HStack(spacing: Scale.Space.s) {
            NoticeLine(kind, text, tokens)
            Button("Show details") { model.sheet = ExportModel.Lines(title: title, lines: lines) }
                .kitButton(.link, tokens)
                .help("List the photos and why")
        }
    }
}

extension ExportModel.PlanState {
    fileprivate var isChecking: Bool { if case .checking = self { true } else { false } }
}

extension ExportModel.RunState {
    /// The step alone, for the change from one to the next.
    fileprivate var step: Int {
        switch self {
        case .idle: 0
        case .running: 1
        case .done: 2
        case .failed: 3
        }
    }
}
