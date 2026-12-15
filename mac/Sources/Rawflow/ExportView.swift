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
import SwiftUI

struct ExportView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @FocusState private var nameFocus: Bool
    @FocusState private var edgeFocus: Bool

    private var model: ExportModel { app.export }

    var body: some View {
        HStack(spacing: 0) {
            ScrollView { form.padding(16) }
                .frame(width: 340)
                .background(tokens(.surface))
            Divider().overlay(Rectangle().fill(tokens(.line)))
            ScrollView { result.padding(24).frame(maxWidth: .infinity, alignment: .topLeading) }
                .background(tokens(.bg))
        }
        .foregroundStyle(tokens(.text))
        .task { await model.load() }
        .onChange(of: app.exportItems.map(\.key)) { model.replan() }
        .sheet(item: Bindable(model).sheet) { sheet in
            VStack(alignment: .leading, spacing: 12) {
                Text(verbatim: sheet.title).font(.headline)
                ScrollView {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(sheet.lines.enumerated()), id: \.offset) { Text(verbatim: $0.element) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                HStack {
                    Spacer()
                    Button("Close") { model.sheet = nil }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 440, height: 300)
        }
    }

    // MARK: Settings

    private var form: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Export").font(.title3.weight(.semibold))
            field("Folder", error: model.errors["dest"]) {
                HStack {
                    Text(verbatim: model.dest ?? "No folder chosen")
                        .foregroundStyle(model.dest == nil ? tokens(.muted) : tokens(.text))
                        .lineLimit(1).truncationMode(.head)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Choose…") { model.choose() }
                }
            }
            field("Photos", error: model.errors["scope"]) {
                Picker("Photos", selection: bind(\.scope, "scope")) {
                    Text("Only what changed").tag(Scope.pending)
                    Text("All").tag(Scope.all)
                }
                .labelsHidden()
            }
            field("Format", error: model.errors["format"]) {
                Picker("Format", selection: bind(\.format, "format")) {
                    Text("JPEG").tag(ExportFormat.jpeg)
                    Text("16-bit TIFF").tag(ExportFormat.tiff16)
                    Text("16-bit PNG").tag(ExportFormat.png16)
                }
                .labelsHidden().pickerStyle(.radioGroup)
            }
            field("Quality \(model.quality)", error: model.errors["quality"]) {
                Slider(
                    value: Binding(get: { Double(model.quality) }, set: { model.quality = Int($0) }), in: 1...100, step: 1
                ) { editing in
                    if !editing { model.commit("quality") }
                }
                .disabled(model.format != .jpeg)
                if model.format != .jpeg {
                    Text("Quality applies to JPEG only.").font(.caption).foregroundStyle(tokens(.muted))
                }
            }
            field("Size", error: model.errors["resize"]) {
                HStack {
                    Picker("Size", selection: bind(\.useEdge, "resize")) {
                        Text("Original").tag(false)
                        Text("Long edge").tag(true)
                    }
                    .labelsHidden()
                    if model.useEdge {
                        TextField("Pixels", text: Bindable(model).edgeDraft)
                            .focused($edgeFocus)
                            .frame(width: 80)
                            .onSubmit { model.commit("resize") }
                            .onChange(of: edgeFocus) { if !edgeFocus { model.commit("resize") } }
                            .accessibilityLabel("Long edge in pixels")
                    }
                }
            }
            DisclosureGroup("More options") {
                VStack(alignment: .leading, spacing: 14) {
                    field("Enlarge", error: model.errors["enlarge"]) {
                        Picker("Enlarge", selection: .constant("off")) { Text("Off").tag("off") }
                            .labelsHidden().disabled(true)
                    }
                    field("File names", error: model.errors["name"]) {
                        TextField("File names", text: Bindable(model).name)
                            .labelsHidden()
                            .focused($nameFocus)
                            .onSubmit { model.commit("name") }
                            .onChange(of: nameFocus) { if !nameFocus { model.commit("name") } }
                        Text(verbatim: "Use {name}, {date}, {seq}, {preset}.").font(.caption)
                            .foregroundStyle(tokens(.muted))
                    }
                    field("Metadata", error: model.errors["metadata"]) {
                        Picker("Metadata", selection: bind(\.metadata, "metadata")) {
                            Text("Keep camera info and location").tag(MetadataMode.all)
                            Text("Keep camera info, drop location").tag(MetadataMode.noGps)
                            Text("Drop all").tag(MetadataMode.none)
                        }
                        .labelsHidden()
                    }
                    field("Speed", error: model.errors["jobs"]) {
                        Picker("Speed", selection: bind(\.jobs, "jobs")) {
                            ForEach(1...8, id: \.self) { Text("\($0) at a time").tag($0) }
                        }
                        .labelsHidden()
                    }
                }
                .padding(.top, 10)
            }
        }
    }

    private func field<Content: View>(_ label: String, error: String?, @ViewBuilder _ content: () -> Content)
        -> some View
    {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: label).font(.caption.weight(.semibold)).foregroundStyle(tokens(.muted))
            content()
            if let error, !error.isEmpty {
                Label { Text(verbatim: error) } icon: { Image(systemName: "exclamationmark.triangle") }
                    .font(.caption).foregroundStyle(tokens(.danger))
            }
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
        if case .done(let report, let names) = model.run {
            done(report, names)
        } else {
            VStack(alignment: .leading, spacing: 12) {
                if model.run.isRunning { progress } else { plan }
                if !model.run.isRunning {
                    Button(exportTitle) { model.start() }.buttonStyle(.borderedProminent).disabled(!canRun)
                }
            }
        }
    }

    private var readyPlan: (items: [String], skipped: [String], unchanged: Int)? {
        guard case .ready(let p) = model.plan else { return nil }
        let skipped = p.skipped.map { pair -> String in
            guard pair.count == 2, case .string(let why) = pair[1] else { return "" }
            return "\(model.nameOf(pair[0])): \(why)"
        }
        let n = p.items.count
        return (p.items.map { ExportModel.base($0.targetPath) }, skipped, max(0, app.exportItems.count - n - p.skipped.count))
    }

    private var count: Int { readyPlan?.items.count ?? 0 }
    private var exportTitle: String { "Export \(AppModel.photos(count))" }
    private var canRun: Bool { count > 0 && !model.errors.values.contains { !$0.isEmpty } && model.run.isIdle }

    @ViewBuilder private var progress: some View {
        let p = model.jobId.flatMap { app.jobs[$0] }
        VStack(alignment: .leading, spacing: 8) {
            Text("Exporting…").font(.headline)
            if let p {
                ProgressView(value: Double(p.done), total: Double(max(p.total, 1)))
                Text("\(p.done) of \(p.total)").foregroundStyle(tokens(.muted))
                if let current = p.current { Text(verbatim: current).font(.caption).foregroundStyle(tokens(.muted)).lineLimit(1) }
            } else {
                ProgressView().controlSize(.small)
            }
            Button("Cancel") { model.cancel() }.disabled(model.jobId == nil)
        }
    }

    @ViewBuilder private var plan: some View {
        if app.exportItems.isEmpty || (readyPlan != nil && count == 0) {
            Text("Nothing to export. Choose photos in Library, or change the scope.")
            Button("Go to Library") { app.go(.library) }.buttonStyle(.borderedProminent)
        } else if case .checking = model.plan {
            HStack { ProgressView().controlSize(.small); Text("Checking…") }
        } else if case .error(let text) = model.plan {
            Label { Text(verbatim: text) } icon: { Image(systemName: "exclamationmark.triangle") }
                .foregroundStyle(tokens(.danger))
        } else if let ready = readyPlan {
            Text(verbatim: "\(AppModel.photos(count)) will be exported").font(.headline)
            if ready.unchanged > 0 { Text(verbatim: "\(ready.unchanged) unchanged skipped").foregroundStyle(tokens(.muted)) }
            Text(verbatim: ready.items.prefix(3).joined(separator: ", ") + (count > 3 ? ", …" : ""))
                .foregroundStyle(tokens(.muted))
            if !ready.skipped.isEmpty {
                detailsLine(
                    "\(ready.skipped.count) warning\(ready.skipped.count == 1 ? "" : "s")",
                    title: "Photos that will be skipped", lines: ready.skipped)
            }
        } else if model.dest == nil {
            Text("Choose a folder to export to.").foregroundStyle(tokens(.muted))
        }
    }

    private func done(_ report: ExportReport, _ names: [String: String]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Label {
                Text(verbatim: "\(report.written.count) exported" + (report.cancelled ? " · cancelled" : ""))
                    .font(.headline)
            } icon: {
                Image(systemName: "checkmark.circle").foregroundStyle(tokens(.success))
            }
            if let stopped = report.stopped {
                Label { Text(verbatim: "Stopped: \(stopped)") } icon: { Image(systemName: "exclamationmark.triangle") }
                    .foregroundStyle(tokens(.warning))
            }
            if !report.failed.isEmpty {
                detailsLine(
                    "\(report.failed.count) failed", title: "Photos that were not exported",
                    lines: report.failed.map { pair in "\(names[pair.first ?? ""] ?? pair.first ?? ""): \(pair.last ?? "")" })
            }
            HStack {
                if let dest = model.dest {
                    Button("Open folder") { NSWorkspace.shared.open(URL(fileURLWithPath: dest)) }
                        .buttonStyle(.borderedProminent)
                }
                Button("Export more") { model.again() }
            }
        }
    }

    private func detailsLine(_ text: String, title: String, lines: [String]) -> some View {
        HStack(spacing: 4) {
            Image(systemName: "exclamationmark.triangle").foregroundStyle(tokens(.warning))
            Text(verbatim: text)
            Button("Show details") { model.sheet = ExportModel.Lines(title: title, lines: lines) }.buttonStyle(.link)
        }
    }
}

extension ExportModel.RunState {
    var isRunning: Bool { if case .running = self { true } else { false } }
    var isIdle: Bool { if case .idle = self { true } else { false } }
}
