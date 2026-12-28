// SPDX-License-Identifier: GPL-3.0-or-later
// The Export view (S15 §5.1, §5.2): the developing tray above; under it a sample photo, and beside that the export presets,
// the choices in one line, the export itself and what came of it. "Change" opens the choices in place. Text from data uses
// `Text(verbatim:)`.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.ExportPlan
import struct RawflowProtocol.ExportReport
import struct RawflowProtocol.ExportSettings
import enum RawflowProtocol.MetadataMode
import enum RawflowProtocol.Scope
import struct RawflowProtocol.TripStatusReq
import SwiftUI

struct ExportView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @State private var open = false
    @State private var stale = LoadPhase.Stage.hidden
    @Environment(\.uiPolicy) private var policy

    private var model: ExportModel { app.export }
    private var idle: Bool { if case .idle = model.run { true } else { false } }
    private var running: Bool { if case .running = model.run { true } else { false } }

    var body: some View {
        ZStack {
            if let failed = model.failed {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "Your export settings could not be read", message: failed,
                    action: KitAction("Try again") { Task { await model.load() } })
            } else if app.exportItems.isEmpty && idle {
                StateCard(
                    tokens: tokens, icon: "photo.on.rectangle", title: "No photos to export",
                    message: "Choose photos in Library, then come back here.",
                    action: KitAction("Go to Library") { app.go(.library) })
            } else {
                ScrollView {
                    page.frame(maxWidth: 1120).padding(Scale.Space.xl).frame(maxWidth: .infinity)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(tokens(.bg))
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .tint(tokens(.accent))
        .task { await model.load() }
        .task { await app.cloud.load() }
        .onChange(of: app.exportItems.map(\.key)) { model.replan() }
        .onChange(of: spoken) { _, text in policy.announce(text) }
        .sheet(item: Bindable(model).sheet) { sheet in
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                PageTitle(sheet.title, tokens)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: Scale.Space.xs) {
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

    private var page: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xl) {
            ExportRoom(model: model, stillWorking: stillWorking, tokens: tokens)
            HStack(alignment: .top, spacing: Scale.Space.xl) {
                SamplePhoto(app: app, tokens: tokens).frame(maxWidth: .infinity)
                controls.frame(width: 440, alignment: .leading)
                    .loading(model.reading, label: "Reading your export settings…") { SkeletonCard(tokens: tokens, lines: 3) }
            }
        }
    }

    // MARK: What is chosen

    private var controls: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            ExportPresetButtons(model: model, tokens: tokens).disabled(running)
            HStack(spacing: Scale.Space.m) {
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    Text(verbatim: choices).font(.scale(.heading)).lineLimit(1).truncationMode(.middle)
                        .help(Text(verbatim: choices))
                    Text(verbatim: details).font(.scale(.label)).muted(tokens).lineLimit(1).truncationMode(.tail)
                        .help(Text(verbatim: details))
                }
                .accessibilityElement(children: .combine)
                Spacer(minLength: 0)
                Button {
                    policy.easeIfClicked(open ? .exit : .unfold) { open.toggle() }
                } label: {
                    HStack(spacing: Scale.Space.xs) {
                        Text("Change")
                        Image(systemName: "chevron.down").rotationEffect(.degrees(changing ? 180 : 0)).accessibilityHidden(true)
                    }
                }
                .kitButton(.secondary, tokens)
                .disabled(running)
                .accessibilityValue(changing ? "Open" : "Closed")
                .help("Size, quality, file type, location and folder")
            }
            // Its room is kept, so the choices under it do not move when the export starts.
            ZStack(alignment: .topLeading) { work }
                .frame(maxWidth: .infinity, minHeight: 104, alignment: .topLeading)
                .motion(.standard, value: model.run.step)
            if changing {
                ExportChoices(app: app, tokens: tokens)
                    .disabled(running).opacity(running ? 0.5 : 1)
                    .transition(startedByPointer ? policy.fade : .identity)
            }
        }
    }

    /// An error opens the choices, so the marked one is always on screen.
    private var changing: Bool { open || model.errors.contains { $0.key != "preset" && !$0.value.isEmpty } }

    private var choices: String {
        let size = model.useEdge ? "\(model.edgeDraft) px" : "full size"
        return "\(model.format.word), \(size)" + (model.dest.map { ", to \(BackupWords.place($0))" } ?? "")
    }

    private var details: String {
        let place =
            switch model.metadata {
            case .all: "Location kept"
            case .noGps: "Location left out"
            case .none: "Camera info and location left out"
            }
        var parts = [place]
        if model.scope == .all { parts.append("photos exported before too") }
        if model.everyVersion { parts.append("every version") }
        if app.cloud.album != nil, model.format == .jpeg { parts.append("then to \"\(model.album)\" in Google Photos") }
        return parts.joined(separator: ", ")
    }

    // MARK: Plan, progress and result

    @ViewBuilder private var work: some View {
        switch model.run {
        case .idle:
            planned.transition(policy.fade)
        case .running:
            RunningLine(
                app: app, tokens: tokens, label: "Exporting…", unit: model.ranFiles ? " files" : " photos", file: true,
                job: model.jobId, stopping: model.cancelling, cancelLabel: "Stop", cancel: model.cancel
            )
            .transition(policy.fade)
        case .done(let report):
            done(report).transition(policy.fade)
        case .failed(let why):
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                NoticeLine(.error, "The export stopped. \(why)", tokens).fixedSize(horizontal: false, vertical: true)
                HStack(spacing: Scale.Space.l) {
                    Button("Try again") { model.exportMissing() }.kitButton(.primary, tokens)
                    Button("Back to the plan") { model.again() }.kitButton(.link, tokens)
                        .help("Check the photos again without exporting")
                }
            }
            .transition(policy.fade)
        }
    }

    @ViewBuilder private var planned: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            if model.dest == nil {
                Button("Choose folder…") { model.choose() }.kitButton(.primary, tokens)
                Text("Choose where the exported photos go.").muted(tokens)
            } else {
                switch model.plan {
                case .checking:
                    Button("Export") {}.kitButton(.primary, tokens, busy: true)
                case .error(let why):
                    AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { model.replan() })
                case .none:
                    AlertLine(
                        tokens: tokens, kind: .warning, text: "The marked choice needs a change.",
                        action: KitAction("Check again") { model.replan() })
                case .ready(let plan):
                    ready(plan)
                }
            }
        }
    }

    @ViewBuilder private func ready(_ plan: ExportPlan) -> some View {
        let count = plan.items.count
        let refused = model.errors.contains { $0.key != "preset" && !$0.value.isEmpty }
        let unchanged = ExportModel.unchanged(plan, of: app.exportItems.count)
        if count == 0 && plan.skipped.isEmpty {
            NoticeLine(.success, "Nothing new to export", tokens)
            Text("These photos are already exported with these choices. Under Change, set Photos to All to export them again.")
                .muted(tokens).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: Scale.Space.l) {
                if app.cloud.album != nil, model.format == .jpeg, !app.cloud.uploads.contains(where: { $0.run.running }) {
                    Button { model.addExisting() } label: { Text(verbatim: "Add them to \"\(model.album)\" in Google Photos") }
                        .kitButton(.secondary, tokens)
                        .help("Upload the exported JPEGs the album does not have yet")
                }
                Button("Go to Library") { app.go(.library) }.kitButton(.link, tokens)
            }
            AlbumUploads(app: app, m: app.cloud, tokens: tokens)
        } else {
            Button { model.start() } label: { Text(verbatim: "Export \(ExportModel.counted(count, files: model.inFiles))") }
                .kitButton(.primary, tokens, busy: model.checking)
                .disabled(count == 0 || refused)
                .help(count == 0 ? "None of these photos can be exported" : refused ? "Change the marked choice first" : "Write the photos to the folder")
            VStack(alignment: .leading, spacing: 0) {
                if unchanged > 0 { NoticeLine(.info, "\(unchanged) already exported and unchanged, so skipped", tokens) }
                if !plan.skipped.isEmpty {
                    detailsLine(
                        .warning, "\(ExportModel.counted(plan.skipped.count, files: model.inFiles)) cannot be exported",
                        title: "Photos that will be skipped"
                    ) {
                        plan.skipped.map { pair in
                            guard pair.count == 2, case .string(let why) = pair[1] else { return "" }
                            return "\(model.nameOf(pair[0])): \(ExportModel.reason(why))"
                        }
                    }
                }
            }
            // An older plan stays, dimmed, while a slow new one is read.
            .opacity(stale == .hidden ? 1 : 0.5)
            .loadStage(model.checking, $stale)
        }
    }

    /// "11 of 12 photos saved to ~/Pictures", from the files themselves and not from the tray, which is slower.
    private func outcome(_ report: ExportReport) -> String {
        let (saved, total) = (model.tray.saved, model.tray.count)
        let to = saved > 0 ? model.ran?.dest.map { " to \(BackupWords.place($0))" } ?? "" : ""
        let all = ExportModel.counted(total, files: model.ranFiles)
        let left = total - saved - model.tray.failed.count
        return (report.cancelled ? "Stopped. " : "") + (saved == total ? "\(all) saved\(to)" : "\(saved) of \(all) saved\(to)")
            + (left > 0 ? ", \(left) not saved yet" : "")
    }

    private func done(_ report: ExportReport) -> some View {
        let missing = model.tray.missing.count
        let trip = model.ranFolder.map { TripStatusReq(folder: $0, trip: nil) }
        let status = trip.flatMap(app.flow.fresh)
        return VStack(alignment: .leading, spacing: Scale.Space.m) {
            HStack(spacing: Scale.Space.m) {
                if missing == 0 {
                    SuccessMark(tokens: tokens, size: KitButton.height)
                } else {
                    let kind = report.cancelled ? NoticeKind.info : .warning
                    Image(systemName: kind.symbol).font(.title2).foregroundStyle(tokens(kind.token)).accessibilityHidden(true)
                }
                Text(verbatim: outcome(report)).font(.scale(.heading)).fixedSize(horizontal: false, vertical: true)
                    .help(Text(verbatim: model.ran?.dest ?? ""))
            }
            if let stopped = report.stopped {
                NoticeLine(.warning, "The export stopped early: \(ExportModel.reason(stopped)).", tokens)
            }
            if let failed = model.failedText() {
                detailsLine(.error, failed, title: "Photos that were not saved", lines: model.failedLines)
            }
            // The photos the plan never took, so the count above is not read as all of them.
            if model.ranSkipped > 0 {
                NoticeLine(.warning, "\(ExportModel.counted(model.ranSkipped, files: model.ranFiles)) could not be exported", tokens)
            }
            HStack(spacing: Scale.Space.m) {
                if missing > 0 {
                    Button { model.exportMissing() } label: { Text(verbatim: again) }.kitButton(.primary, tokens)
                        .help("Export only the photos that are missing, with the same choices as before")
                } else if let status {
                    FlowButtons(app: app, status: status, afterExport: true, tokens: tokens).transition(policy.fadeIn)
                } else if let why = trip.flatMap({ app.flow.errors[$0] }) {
                    AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { app.flow.changed() })
                }
            }
            // Its place is kept while the core is asked what is next.
            .frame(minHeight: trip == nil && missing == 0 ? 0 : KitButton.height)
            if let left = status?.notExported, left > 0, missing == 0 {
                Text(verbatim: "\(AppModel.photos(left)) of this trip not exported yet").muted(tokens)
            }
            AlbumUploads(app: app, m: app.cloud, tokens: tokens)
            HStack(spacing: Scale.Space.l) {
                if let dest = model.ran?.dest, model.tray.saved > 0 {
                    Button("Show in Finder") { NSWorkspace.shared.open(URL(fileURLWithPath: dest)) }
                        .kitButton(trip == nil && missing == 0 ? .primary : .link, tokens)
                        .help(Text(verbatim: dest))
                }
                Button("Export more") { model.again() }.kitButton(.link, tokens)
                    .help("Go back to the plan")
                if trip == nil { Button("Go to Library") { app.go(.library) }.kitButton(.link, tokens) }
            }
        }
        .readsTrip(app, trip)
    }

    private var again: String {
        let failed = model.tray.failed
        if failed.count < model.tray.missing.count { return "Export the rest" }
        return failed.count == 1 ? "Try photo \(failed[0] + 1) again" : "Try \(failed.count) again"
    }

    private func detailsLine(
        _ kind: NoticeKind, _ text: String, title: String, lines: @escaping () -> [String]
    ) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
            NoticeLine(kind, text, tokens).fixedSize(horizontal: false, vertical: true)
            Button("Show details") { model.sheet = ExportModel.Lines(title: title, lines: lines()) }
                .kitButton(.link, tokens).fixedSize()
                .help("List the photos and why")
        }
    }

    // MARK: Words that follow the files

    /// The engine counts files it is done with, saved or not, so this does not say "saved".
    private var stillWorking: String {
        guard let progress = model.jobId.flatMap({ app.jobs[$0] }) else { return "Still working" }
        return "Still working: \(progress.done) of \(progress.total) done"
            + ExportTray.timeLeft(elapsed: ExportModel.now - model.startedAt, done: progress.done, total: progress.total)
    }

    /// Read aloud when it changes: the start, a failure, a stop and the end, not every photo.
    private var spoken: String {
        let failed = model.failedText().map { " " + $0 } ?? ""
        return switch model.run {
        case .idle: ""
        case .running: "Exporting \(ExportModel.counted(model.tray.count, files: model.ranFiles))." + failed
        case .done(let report):
            outcome(report) + "." + (report.stopped.map { " The export stopped early: \(ExportModel.reason($0))." } ?? "") + failed
        case .failed(let why): "The export stopped. \(why)"
        }
    }
}

/// One of the photos beside the choices. Once the engine can make its file, it shows that file and what it weighs.
private struct SamplePhoto: View {
    let app: AppModel
    let tokens: Tokens
    @State private var file: ExportModel.SampleFile?

    private var model: ExportModel { app.export }

    /// The settings are kept when the slider comes to rest, so this changes then and not during a drag.
    private struct Ask: Equatable {
        let settings: ExportSettings?
        let hash: String?
    }

    var body: some View {
        let item = app.exportItems.first
        let thumb = item.flatMap { app.thumbs[$0.key] ?? app.lastThumbs[$0.key] }
        let ask = Ask(
            settings: model.saved, hash: item.flatMap { if case .hash(let hash) = $0.key { hash } else { nil } })
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            FadeImage(
                image: file?.image ?? thumb, failed: item.map { app.failedThumbs.contains($0.key) } ?? true, tokens: tokens
            )
            .accessibilityLabel(Text(verbatim: "Sample photo, \(item?.name ?? "")"))
            .task(id: thumb == nil ? item?.key : nil) { if let item { await app.thumbnail(item) } }
            // Two lines, kept while there is nothing true to say about the weight.
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: item?.name ?? " ").lineLimit(1).truncationMode(.middle)
                Text(verbatim: file.map { "\(size($0.bytes)), about \(size($0.allBytes)) for all" } ?? " ").monospacedDigit()
            }
            .font(.scale(.label)).muted(tokens)
        }
        .frame(maxWidth: 520)
        .task(id: ask) {
            guard let make = model.makeSample, let settings = ask.settings, let hash = ask.hash else { return file = nil }
            let made = await make(settings, hash)
            if !Task.isCancelled { file = made }
        }
    }

    private func size(_ bytes: Int) -> String { bytes.formatted(.byteCount(style: .file)) }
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
