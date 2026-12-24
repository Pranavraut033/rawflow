// SPDX-License-Identifier: GPL-3.0-or-later
// The Backups view (S10 §2.7): past backups, newest first, with their state; check one or all; restore one to a folder
// on this Mac after a plan. Text from data uses `Text(verbatim:)`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.BackupRun
import struct RawflowProtocol.RestorePlan
import struct RawflowProtocol.RestoreReport
import SwiftUI

struct BackupsView: View {
    let app: AppModel
    @Bindable var model: BackupsModel
    let tokens: Tokens
    /// The restore ran while this view was open.
    @State private var ran = false
    @Environment(\.uiPolicy) private var policy

    private var reading: Bool { model.runs == nil && model.failed == nil }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            header
            if model.checkRun.running {
                running(
                    model.checking.map { "Checking \($0)…" } ?? "Checking every backup…",
                    note: "Every file is read again, so a large backup takes a while. You can go on working.",
                    job: model.checkRun.job, cancel: model.cancelCheck)
            }
            if model.restoreRun.running {
                running(
                    "Restoring \(model.restoring)…", note: "Each copy is checked. You can go on working.",
                    job: model.restoreRun.job, cancel: model.cancelRestore)
            }
            if let report = model.restoreRun.value { result(report).transition(policy.fadeIn) }
            list
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .loading(reading, label: "Reading your backups…") {
                    VStack(spacing: Scale.Space.s) {
                        ForEach(0..<5, id: \.self) { _ in SkeletonRow(tokens: tokens, height: BackupRow.height) }
                    }
                }
        }
        .motion(.standard, value: model.checkRun.phase)
        .motion(.standard, value: model.restoreRun.phase)
        .padding(Scale.Space.l)
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .tint(tokens(.accent))
        .background(tokens(.bg))
        .notes(model.restoreRun.running, $ran)
        // Again after every job and when the window comes to the front: a drive may have been connected.
        .task(id: app.flow.turn) { await model.load() }
        .sheet(isPresented: Binding(get: { model.plan != nil }, set: { if !$0 { model.plan = nil } })) {
            if let plan = model.plan { confirm(plan) }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.s) {
                PageTitle("Backups", tokens)
                Spacer()
                Button("Check all") { Task { await model.check() } }
                    .kitButton(.primary, tokens)
                    .disabled(model.checkRun.running || (model.runs ?? []).isEmpty)
                    .help("Read every backed-up file again and make sure none is missing or changed")
            }
            if app.learningMode {
                Text("Checking compares each copy with the original's fingerprint, so you know the backup is good.")
                    .font(.scale(.label)).muted(tokens)
            }
        }
    }

    private func running(_ label: String, note: String, job: Int?, cancel: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            RunningLine(app: app, tokens: tokens, label: label, unit: " files", job: job, cancel: cancel)
            Text(verbatim: note).font(.scale(.label)).muted(tokens)
        }
        .transition(policy.fadeIn)
    }

    // MARK: The list

    @ViewBuilder private var list: some View {
        if let runs = model.runs {
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                if let why = model.failed {
                    AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await model.load() } })
                }
                if runs.isEmpty {
                    StateCard(
                        tokens: tokens, icon: "externaldrive", title: "No backups yet",
                        message: "Your backups appear here after the first Back up.")
                } else {
                    ScrollView {
                        LazyVStack(spacing: Scale.Space.xs) {
                            ForEach(runs, id: \.id) { BackupRow(run: $0, model: model, tokens: tokens) }
                        }
                    }
                }
            }
        } else if let why = model.failed {
            StateCard(
                tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                title: "Your backups could not be read", message: why,
                action: KitAction("Try again") { Task { await model.load() } })
        }
    }

    // MARK: Restore

    private func confirm(_ plan: RestorePlan) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Restore \(plan.trip)", tokens)
            Text(verbatim: BackupWords.sentence(plan)).fixedSize(horizontal: false, vertical: true)
                .help(Text(verbatim: plan.target))
            Text(verbatim: "\(CardModel.bytes(plan.bytes)) in all. Restoring never overwrites a file or an edit, and the backup itself is not changed.")
                .font(.scale(.label)).muted(tokens)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { model.plan = nil }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
                Button("Restore") { Task { await model.apply(plan.id, trip: plan.trip) } }
                    .kitButton(.primary, tokens).keyboardShortcut(.defaultAction)
            }
        }
        .sheetPage(tokens)
    }

    private func result(_ report: RestoreReport) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.s) {
                if report.failed.isEmpty && !report.cancelled {
                    SuccessLine(tokens: tokens, text: BackupWords.restored(report), draws: ran)
                } else {
                    NoticeLine(report.failed.isEmpty ? .info : .error, BackupWords.restored(report), tokens)
                }
                Spacer()
                if let folder = report.folder {
                    Button("Show in Library") { app.card.openInLibrary(folder) }.kitButton(.secondary, tokens)
                }
                if report.cancelled || !report.failed.isEmpty {
                    Button(report.cancelled ? "Restore the rest" : "Try again") {
                        Task { await model.apply(report.plan, trip: report.trip) }
                    }
                    .kitButton(.secondary, tokens)
                    .help("Copy only what is missing, into the same folder")
                }
                Button("Close", systemImage: "xmark") { model.dismissResult() }.kitButton(.icon(), tokens).help("Close")
            }
            if let note = BackupWords.editsNote(report) {
                Text(verbatim: note).font(.scale(.label)).muted(tokens)
            }
            if !report.failed.isEmpty {
                FileList(tokens: tokens, lines: report.failed.map { "\($0.file): \($0.error)" })
            }
        }
        .boxed(tokens)
    }
}

/// One backup: when, which trip, where, what, its state, and Restore.
private struct BackupRow: View {
    static let height: CGFloat = 44
    let run: BackupRun
    let model: BackupsModel
    let tokens: Tokens

    var body: some View {
        let mark = BackupWords.mark(run)
        let away = run.connected == false
        HStack(spacing: Scale.Space.m) {
            HStack(spacing: Scale.Space.m) {
                Text(verbatim: BackupWords.day(run.at)).monospacedDigit().muted(tokens)
                    .frame(width: 92, alignment: .leading)
                    .help(Text(verbatim: BackupWords.day(run.at, time: true)))
                cell(run.trip)
                cell(BackupWords.places(run)).muted(tokens)
                cell(BackupWords.parts(run)).muted(tokens)
                Label {
                    Text(verbatim: mark.text).lineLimit(2)
                } icon: {
                    Image(systemName: mark.symbol).foregroundStyle(tokens(mark.tone))
                }
                .font(.scale(.label))
                .frame(width: 210, alignment: .leading)
                .help(Text(verbatim: mark.hint))
            }
            .accessibilityElement(children: .combine)
            Button("Restore…") { model.restore(run) }
                .kitButton(.secondary, tokens, busy: model.planning == run.id)
                .disabled(away || model.planning != nil || model.restoreRun.running)
                .help(away ? "Connect the drive to restore this backup" : "Copy this backup to a folder on this Mac")
                .accessibilityLabel(Text(verbatim: "Restore \(run.trip)"))
            Menu {
                checkButton
            } label: {
                Label("More for \(run.trip)", systemImage: "ellipsis")
            }
            .menuStyle(.button).menuIndicator(.hidden).kitButton(.icon(), tokens).fixedSize()
            .help("Check this backup")
        }
        .padding(.horizontal, Scale.Space.m)
        .frame(minHeight: Self.height)
        .hoverRow(tokens)
        .contextMenu { checkButton }
    }

    private var checkButton: some View {
        Button("Check this backup") { Task { await model.check(run) } }.disabled(model.checkRun.running)
    }

    /// The three text columns share the width evenly, so they line up from row to row.
    private func cell(_ text: String) -> some View {
        Text(verbatim: text).lineLimit(1).truncationMode(.middle)
            .frame(maxWidth: .infinity, alignment: .leading)
            .help(Text(verbatim: text))
    }
}
