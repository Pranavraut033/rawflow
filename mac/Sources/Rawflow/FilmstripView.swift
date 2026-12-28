// SPDX-License-Identifier: GPL-3.0-or-later
// The filmstrip under the canvas, its tiles, and the line over it: what to do with several photos, and how it went.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Item
import struct RawflowProtocol.JobProgress
import SwiftUI

/// One line, always there, so the photo above never moves.
struct StripLine: View {
    let model: EditModel
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let app = model.app
        let n = app.editTargets.count
        HStack(spacing: Scale.Space.s) {
            if n > 1 {
                Text(verbatim: "\(n) selected").fontWeight(.semibold).numberRoll(n)
                Group {
                    AutoBatchButton(app: app, keys: app.editTargets, kind: .chip(on: false), tokens: tokens)
                    Button("Apply this edit…") { app.applyPicker() }
                        .help(Text(verbatim: "Put this photo's edit on the \(n) selected photos"))
                    Button("Suggest looks") { app.autoEdit() }
                        .help(Text(verbatim: "Pick a look for each of the \(n) selected photos"))
                }
                .kitButton(.chip(on: false), tokens)
                .disabled(model.controlsOff || app.batchRunning)
                Button("Select none") { app.perform("select.none") }.kitButton(.link, tokens).foregroundStyle(tokens(.muted))
            } else if app.items.count > 1 {
                Text("⌘-click or ⇧-click photos to change several at once").foregroundStyle(tokens(.muted))
            }
            Spacer(minLength: Scale.Space.s)
            BatchLine(app: app, tokens: tokens)
            ForEach(Navigation.tray(app.jobs, view: .edit), id: \.progress.job) { row in
                JobChip(label: row.label, progress: row.progress, tokens: tokens) { app.cancel(row.progress.job) }
            }
        }
        .font(.scale(.label))
        .lineLimit(1)
        .padding(.horizontal, Scale.Space.m)
        .frame(height: 32)
        .motion(.standard, value: n > 1)
    }
}

struct FilmstripView: View {
    fileprivate static let photo = CGSize(width: 96, height: 64)
    static let height = Film.frame(photo).height + Scale.Space.s * 2

    @Bindable var model: EditModel
    let tokens: Tokens
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: 0) {
            // Beside the photos, not among them, so no tile moves.
            if let error = model.itemsError {
                HStack(spacing: Scale.Space.s) {
                    NoticeLine(.error, error, tokens).lineLimit(3)
                    Button("Try again") { Task { await model.app.loadItems() } }.kitButton(.secondary, tokens)
                }
                .padding(.horizontal, Scale.Space.m)
                .frame(maxWidth: model.items.isEmpty ? .infinity : 360)
            }
            ScrollViewReader { scroller in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 0) {
                        ForEach(Array(model.items.enumerated()), id: \.element.id) { i, item in
                            FilmTile(model: model, item: item, number: i + 1, tokens: tokens) { pick(item) }
                        }
                    }
                    .padding(.horizontal, Scale.Space.s)
                    .padding(.vertical, Scale.Space.s)
                }
                // The open photo stays in sight, at once: the arrow keys change it.
                .onChange(of: model.current?.id, initial: true) { _, id in if let id { scroller.scrollTo(id) } }
            }
        }
        .focusable()
        .focused(focus, equals: .filmstrip)
        .focusEffectDisabled() // ponytail: no region ring until the accessibility pass
        .onKeyPress(keys: [.tab, EditView.backTab]) { tab($0, .filmstrip) }
        .onKeyPress { model.app.key($0, focus: .filmstrip) }
    }

    /// Click opens the photo alone, ⌘-click adds or drops one (not the open photo), ⇧-click selects the range from the
    /// anchor (Tauri `Edit.tsx` `pick`). The selection is Library's.
    private func pick(_ item: Item) {
        let app = model.app
        let mods = NSEvent.modifierFlags
        // ⌘ and ⇧ leave the focus on the open photo, so leaving Edit and coming back keeps it open.
        if let open = model.current, mods.contains(.command) || mods.contains(.shift) {
            if app.selection.cursor != open.itemId { app.selection.focus(open.itemId) }
            policy.easeIfClicked(.standard) {
                if mods.contains(.command) {
                    if item.key != open.key { app.selection.toggle(item.itemId, in: app.items) }
                } else {
                    app.selection.selectRange(to: item.itemId, in: app.items)
                }
            }
        } else {
            model.pick(item)
        }
    }
}

/// One photo of the filmstrip. No focus ring: the strip takes the focus as a whole (arrow keys move the photo), and the
/// current photo's outline shows where you are.
private struct FilmTile: View {
    let model: EditModel
    let item: Item
    let number: Int
    let tokens: Tokens
    let pick: () -> Void

    var body: some View {
        let app = model.app
        let image = app.thumbs[item.key]
        let failed = app.failedThumbs.contains(item.key)
        let current = model.current?.key == item.key
        let selected = app.selection.contains(item.key)
        let versions = VersionTabs.badge(item.versions)
        let flag = app.marked(item).flag
        Button(action: pick) {
            FilmFrame(number: "\(number)", chosen: current, alsoChosen: selected, tokens: tokens) {
                FadeImage(
                    image: image ?? app.lastThumbs[item.key], failed: failed,
                    contentMode: .fill, cornerRadius: .zero, tokens: tokens
                )
                .frame(width: FilmstripView.photo.width, height: FilmstripView.photo.height)
                .opacity(flag == .reject ? 0.45 : 1)
                .overlay(alignment: .topLeading) {
                    if flag != .none {
                        mark(flag == .pick ? "checkmark.circle.fill" : "xmark.circle.fill", .surface, flag == .pick ? .success : .danger)
                    }
                }
                .overlay(alignment: .topTrailing) {
                    if selected && !current { mark("checkmark.circle.fill", .onAccent, .accent) }
                }
                .overlay(alignment: .bottomTrailing) {
                    if item.offline {
                        HintChip("Offline", symbol: "externaldrive.badge.xmark", tokens).padding(Scale.Space.xs)
                    }
                }
                .overlay(alignment: .bottomLeading) {
                    if let versions {
                        HintChip("\(versions)", symbol: "square.on.square", tokens).padding(Scale.Space.xs)
                    }
                }
            }
        }
        .kitButton(.frame, tokens)
        .help(Text(verbatim: item.name))
        .accessibilityLabel(Text(verbatim: item.name + (flag == .pick ? ", kept" : flag == .reject ? ", rejected" : "") + (versions.map { ", \($0) versions" } ?? "") + (item.offline ? ", offline" : "")))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .contextMenu {
            // On the selection when this photo is in it, else on this photo alone.
            let acted = selected ? app.items.filter { app.selection.contains($0.key) } : [item]
            Button("Keep") { app.flag(.pick, targets: acted) }
            Button("Reject") { app.flag(.reject, targets: acted) }
            Button("Unflag") { app.flag(.none, targets: acted) }
        }
        // Asks again when the key changes (the photo was read), an edit dropped the image, or a failure was cleared.
        .task(id: image == nil && !failed ? item.key : nil) { await app.thumbnail(item) }
    }

    /// On a disc of its own, so it is told apart from any photo.
    private func mark(_ symbol: String, _ glyph: Token, _ disc: Token) -> some View {
        Image(systemName: symbol).font(.scale(.body)).foregroundStyle(tokens(glyph), tokens(disc))
            .padding(1).background(tokens(.surface), in: .circle)
            .padding(Scale.Space.xs)
    }
}

/// At the right of the line over the filmstrip: the running paste, apply or Auto batch with Cancel (Tauri `TopBar.tsx`), then the last batch's
/// line with Undo and its skipped photos (Tauri `ActionBar.tsx`). Not animated: a key can start a batch (⌘V).
struct BatchLine: View {
    let app: AppModel
    let tokens: Tokens
    @State private var details = false

    private func label(_ p: JobProgress) -> String? {
        switch p.kind {
        case .pasteBatch: "Pasting…"
        case .applyPresetBatch: "Applying…"
        case .autoBatch: "Auto…"
        default: nil
        }
    }

    var body: some View {
        let running = app.jobs.values.sorted { $0.job < $1.job }.first { label($0) != nil }
        HStack(spacing: 0) {
            // A finished batch with nothing skipped is a toast (`runBatch`); the line stays for one that is running,
            // failed, or has skipped photos to show.
            let note = app.editBatch.flatMap { $0.report.map { !$0.skipped.isEmpty } ?? ($0.kind == .error) ? $0 : nil }
            if running != nil || note != nil {
                Group {
                    if let running, let text = label(running) {
                        JobChip(label: text, progress: running, tokens: tokens) { app.cancel(running.job) }
                    } else if let note {
                        HStack(spacing: Scale.Space.s) {
                            NoticeLine(kind(note), note.text, tokens)
                            if let r = note.report, !r.skipped.isEmpty {
                                Button("Show details") { details = true }.kitButton(.link, tokens)
                            }
                            if let r = note.report, !r.changed.isEmpty, !note.undone {
                                Button("Undo") { app.undoBatch(inEdit: true) }.kitButton(.link, tokens)
                            }
                        }
                        .font(.scale(.label))
                        .accessibilityElement(children: .contain)
                    }
                }
                .sheet(isPresented: $details) { SkippedSheet(report: app.editBatch?.report) }
            }
        }
    }

    /// What the line says, as a symbol: skipped photos are a warning; a finished batch that changed some is a success.
    private func kind(_ note: BatchNote) -> NoticeKind {
        guard let report = note.report else { return .info }
        if !report.skipped.isEmpty { return .warning }
        return report.changed.isEmpty ? .info : .success
    }
}
