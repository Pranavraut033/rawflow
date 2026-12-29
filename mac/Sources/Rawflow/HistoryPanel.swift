// SPDX-License-Identifier: GPL-3.0-or-later
// The History tab of the right panel (S15 §3.7): what each step changed, from what to what, and when. The words, the
// values, their order and what folds are the core's (`library_history_rows`).
import RawflowKit
import struct RawflowProtocol.FoldedStep
import struct RawflowProtocol.HistoryRow
import SwiftUI

extension HistoryRow {
    /// The row's oldest step: it stays the same while newer ones fold into the row.
    var key: Int { steps.last?.seq ?? seq }
    /// Its place among the panel's stops.
    var stop: String { String(key) }
}

extension FoldedStep {
    var stop: String { "step.\(seq)" }
}

/// Newest first, with the named steps once more at the top. The pointer on a step shows it on the photo, a click goes there.
struct HistoryList: View {
    let model: EditModel
    let tokens: Tokens
    /// A click changed what is under "Named": the rows glide, for a key they jump.
    @State private var clicked = false
    /// The stop Return was pressed on: its row may be part of another one once the list is read again.
    @State private var pressed: PanelStop?
    @Environment(\.panelFocus) private var focus
    @Environment(\.uiPolicy) private var policy

    static let named = "history.named"
    static let steps = "history"

    var body: some View {
        content
            .loading(model.opening && model.history == nil, label: "Reading the history…") {
                VStack(spacing: Scale.Space.m) {
                    ForEach(0..<6, id: \.self) { _ in SkeletonRow(tokens: tokens) }
                }
            }
            .padding(PanelView.rowPadding)
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let error = model.historyError {
                HStack {
                    NoticeLine(.error, error, tokens).fixedSize(horizontal: false, vertical: true)
                    Button("Try again") { Task { await model.loadHistory() } }.kitButton(.link, tokens)
                }
            } else if model.history?.isEmpty == true {
                Text("No edits yet. Each change you make is listed here, and a click goes back to it.")
                    .foregroundStyle(tokens(.muted)).fixedSize(horizontal: false, vertical: true)
                    .frame(minHeight: UIPolicy.minimumTarget)
            }
            let named = model.namedSteps
            if !named.isEmpty {
                part("Named", named, Self.named).padding(.bottom, Scale.Space.m)
            }
            if let rows = model.history, !rows.isEmpty { part("Steps, newest first", rows, Self.steps) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .slides(clicked, value: model.namedSteps.map(\.key))
        .onChange(of: model.namedSteps.map(\.key)) { clicked = false }
        .onChange(of: model.history) { keepFocus() }
    }

    /// After Return the keyboard stays in the list: on its row, or on the current one when that row is gone.
    private func keepFocus() {
        guard let stop = pressed else { return }
        pressed = nil
        guard focus?.wrappedValue == nil || focus?.wrappedValue == stop else { return }  // it went elsewhere since
        let there = model.history?.contains { row in
            row.stop == stop.control || row.steps.contains { $0.stop == stop.control }
        }
        if there == false, let row = model.history?.first(where: \.isCurrent) {
            focus?.wrappedValue = PanelStop(section: Self.steps, control: row.stop)
        }
    }

    private func part(_ title: String, _ rows: [HistoryRow], _ section: String) -> some View {
        let several = model.app.editTargets.count > 1 && !model.app.batchRunning
        return VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: title, tokens: tokens).panelStop(nil, ring: tokens)
            ForEach(rows, id: \.key) { row in
                StepRow(model: model, row: row, section: section, several: several, clicked: $clicked, pressed: $pressed, tokens: tokens)
                    .transition(clicked ? policy.fade : .identity)
            }
        }
        .environment(\.panelSection, section)
    }
}

/// When a step was made, after its place beside the current one: "Now · 14:32".
private func when(_ time: String, current: Bool, later: Bool) -> String {
    (current ? "Now · " : later ? "Later · " : "") + BackupWords.short(time)
}

private struct StepRow: View {
    let model: EditModel
    let row: HistoryRow
    let section: String
    /// More photos than the open one are selected.
    let several: Bool
    @Binding var clicked: Bool
    @Binding var pressed: PanelStop?
    let tokens: Tokens
    @State private var hovered = false
    @Environment(\.panelFocus) private var focus
    @Environment(\.uiPolicy) private var policy

    /// The icon's column, and where what is under a title starts.
    private static let icon = UIPolicy.minimumTarget
    fileprivate static let indent = Scale.Space.s + icon + Scale.Space.s

    private var naming: Bool { model.naming?.seq == row.seq && model.naming?.section == section }
    private var folded: Bool { section == HistoryList.steps && !row.steps.isEmpty }
    private var open: Bool { model.openSteps.contains(row.key) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            line
            if folded {
                fold
                if open {
                    ForEach(row.steps, id: \.seq) { step in
                        SubStep(model: model, row: row, step: step, several: several, pressed: $pressed, tokens: tokens)
                    }
                    .transition(policy.fade)
                }
            }
        }
        .padding(.horizontal, -Scale.Space.s)  // the button's own inset, so the icons line up with the headings
    }

    private var line: some View {
        HStack(alignment: .top, spacing: 0) {
            if naming || row.blocked != nil {
                face.padding(.horizontal, Scale.Space.s).accessibilityElement(children: naming ? .contain : .combine)
            } else {
                Button { model.go(to: row.seq) } label: { face }
                    .kitButton(.row(), tokens)
                    .help(row.kept ? "Brings this edit back as a new step" : "")
                    .accessibilityLabel(Text(verbatim: spoken))
                    .accessibilityHint(row.kept ? "Brings this edit back as a new step" : "Goes to this step")
                    .accessibilityAddTraits(row.isCurrent ? .isSelected : [])
            }
            bookmark
        }
        .contentShape(.rect)
        .onHover { hovered = $0 }
        .stepPreview(model, row.blocked == nil && !row.isCurrent ? row.seq : nil)
        .contextMenu {
            StepMenu(
                model: model, seq: row.seq, title: row.title, name: row.name, section: section,
                usable: row.blocked == nil, current: row.isCurrent, several: several, clicked: $clicked)
        }
        .panelStop(row.stop, ring: tokens)
        .onPanelKey { key in
            guard !naming else { return false }  // the keys are the name field's
            switch key {
            case .enter where row.blocked == nil:
                if !row.isCurrent { pressed = PanelStop(section: section, control: row.stop) }
                model.go(to: row.seq)
            case .step(let by) where folded && abs(by) == 1: setOpen(by > 0)
            case .reset: if let name = row.name { model.removeName(row.seq, name) }
            case .name: model.beginNaming(row.seq, name: row.name, title: row.title, in: section)
            default: return false
            }
            return true
        }
    }

    // MARK: What a row says

    private var face: some View {
        HStack(alignment: .top, spacing: Scale.Space.s) {
            // The current step is told by the filled square and the weight, not by the colour alone.
            Image(systemName: Self.symbol(row.section))
                .foregroundStyle(tokens(row.isCurrent ? .onAccent : .muted))
                .frame(width: Self.icon, height: Self.icon)
                .background(row.isCurrent ? tokens(.accent) : .clear, in: .rect(cornerRadius: Scale.Radius.small))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                // With nothing else to say, the time shares the first line.
                let short = second.isEmpty && values == nil
                HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
                    if naming { NameField(model: model, seq: row.seq, section: section, back: stand, tokens: tokens) } else { change }
                    if short {
                        Spacer(minLength: 0)
                        time
                    }
                }
                .frame(minHeight: UIPolicy.minimumTarget)
                if !short {
                    HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
                        Text(verbatim: second).lineLimit(3).fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 0)
                        time
                    }
                    .font(.scale(.caption)).foregroundStyle(tokens(.muted))
                }
            }
        }
        .padding(.vertical, Scale.Space.xs)
    }

    private var time: some View {
        Text(verbatim: when(row.createdAt, current: row.isCurrent, later: row.isLater))
            .font(.scale(.caption)).foregroundStyle(tokens(.muted)).monospacedDigit().fixedSize()
    }

    /// "Blacks    +35 → +25", on two lines where one is too narrow for both.
    @ViewBuilder private var change: some View {
        let title = Text(verbatim: row.name ?? row.title)
            .fontWeight(row.isCurrent ? .semibold : .regular)
            .foregroundStyle(tokens(row.isLater || row.blocked != nil ? .muted : .text))
        if let values {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: Scale.Space.s) {
                    title.lineLimit(1).fixedSize()
                    Spacer(minLength: 0)
                    values.fixedSize()
                }
                VStack(alignment: .leading, spacing: 0) {
                    title.lineLimit(2)
                    values.lineLimit(2)
                }
            }
        } else {
            title.lineLimit(2).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var values: Text? {
        guard let old = row.old, let new = row.new else { return nil }
        return Text(verbatim: "\(old) → \(new)").monospacedDigit().foregroundStyle(tokens(row.isLater ? .muted : .text))
    }

    /// Why it cannot be opened; else what a named step changed, and the reason or what a paste brought.
    private var second: String {
        if let blocked = row.blocked { return blocked }
        let change = row.name.flatMap { $0 == row.title ? nil : row.title }
        return [change, row.detail].compactMap { $0 }.joined(separator: " · ")
    }

    private var spoken: String {
        var parts = [row.name ?? row.title]
        if let old = row.old, let new = row.new { parts.append("from \(old) to \(new)") }
        parts += [second, BackupWords.short(row.createdAt)].filter { !$0.isEmpty }
        if row.isCurrent { parts.append("current") }
        if row.isLater { parts.append("later") }
        return parts.joined(separator: ", ")
    }

    static func symbol(_ section: String) -> String {
        switch section {
        case "geometry": EditTool.crop.symbol
        case "retouch": EditTool.retouch.symbol
        case "masks": EditTool.masks.symbol
        case "look": EditTool.look.symbol
        case "auto": "wand.and.stars"
        case "paste": "doc.on.clipboard"
        case "reset": "arrow.counterclockwise"
        case "version": "square.on.square"
        case "file": "photo"
        default: SectionView.symbol(section) ?? EditTool.fineTune.symbol
        }
    }

    // MARK: Its name

    /// Keeps its place while hidden.
    private var bookmark: some View {
        let shown = row.name != nil || hovered || focus?.wrappedValue == PanelStop(section: section, control: row.stop)
        let label = row.name == nil ? "Name this step" : "Remove the name"
        return Button(label, systemImage: row.name == nil ? "bookmark" : "bookmark.fill") {
            if let name = row.name {
                clicked = startedByPointer
                model.removeName(row.seq, name)
            } else {
                model.beginNaming(row.seq, name: nil, title: row.title, in: section)
            }
        }
        .kitButton(.icon(), tokens)
        .help(Text(verbatim: label + (row.name == nil ? " (N)" : " (Backspace)")))
        .opacity(shown ? 1 : 0)
        .padding(.top, Scale.Space.xs)
    }

    /// The keyboard goes back to the row from its name field.
    private func stand() { focus?.wrappedValue = PanelStop(section: section, control: row.stop) }

    // MARK: Its folded steps

    private var fold: some View {
        Button { policy.easeIfClicked(open ? .exit : .standard) { setOpen(!open) } } label: {
            HStack(spacing: Scale.Space.xs) {
                Text(verbatim: "\(row.steps.count) steps")
                Image(systemName: "chevron.right").imageScale(.small).rotationEffect(.degrees(open ? 90 : 0))
            }
            .font(.scale(.caption)).foregroundStyle(tokens(.muted))
        }
        .kitButton(.link, tokens)
        .accessibilityValue(open ? "expanded" : "collapsed")
        .padding(.leading, Self.indent)
    }

    private func setOpen(_ on: Bool) {
        if on { model.openSteps.insert(row.key) } else { model.openSteps.remove(row.key) }
    }
}

/// One of the steps a row folds.
private struct SubStep: View {
    let model: EditModel
    let row: HistoryRow
    let step: FoldedStep
    let several: Bool
    @Binding var pressed: PanelStop?
    let tokens: Tokens

    var body: some View {
        let current = row.isCurrent && step.seq == row.seq
        let name = step.seq == row.seq ? row.name : nil
        let change = step.old.flatMap { old in step.new.map { "\(old) → \($0)" } } ?? row.title
        let time = when(step.createdAt, current: current, later: row.isLater)
        Button { model.go(to: step.seq) } label: {
            HStack(spacing: Scale.Space.s) {
                Text(verbatim: change).fontWeight(current ? .semibold : .regular).lineLimit(1)
                    .foregroundStyle(tokens(row.isLater ? .muted : .text))
                Spacer(minLength: 0)
                Text(verbatim: time).font(.scale(.caption)).foregroundStyle(tokens(.muted)).fixedSize()
            }
            .monospacedDigit()
        }
        .kitButton(.row(), tokens)
        .accessibilityLabel(Text(verbatim: "\(row.title), \(change), \(time)"))
        .accessibilityHint("Goes to this step")
        .stepPreview(model, current ? nil : step.seq)
        .contextMenu {
            StepMenu(
                model: model, seq: step.seq, title: row.title, name: name,
                section: HistoryList.steps, usable: true, current: current, several: several, clicked: .constant(false))
        }
        .panelStop(step.stop, ring: tokens)
        .onPanelKey { key in
            switch key {
            case .enter:
                if !current { pressed = PanelStop(section: HistoryList.steps, control: step.stop) }
                model.go(to: step.seq)
            case .name: model.beginNaming(step.seq, name: name, title: row.title, in: HistoryList.steps)
            default: return false
            }
            return true
        }
        .padding(.leading, StepRow.indent - Scale.Space.s)
        .padding(.trailing, UIPolicy.minimumTarget)  // under the row's own times
    }
}

private struct StepMenu: View {
    let model: EditModel
    let seq: Int
    let title: String
    let name: String?
    let section: String
    let usable: Bool
    let current: Bool
    let several: Bool
    @Binding var clicked: Bool

    var body: some View {
        Button("Go to this step") { model.go(to: seq) }.disabled(!usable || current)
        Button("Copy this edit") { model.copyEdits(step: seq) }.disabled(!usable)
        Button("Apply to the selected photos…") { model.applyStep(seq) }.disabled(!usable || !several)
        Divider()
        Button(name == nil ? "Name this step…" : "Rename…") {
            model.beginNaming(seq, name: name, title: title, in: section)
        }
        if let name {
            Button("Remove the name") {
                clicked = true
                model.removeName(seq, name)
            }
        }
    }
}

/// The name of a step while it is typed, in the title's place. Return and leaving the field save, Esc keeps the name before.
private struct NameField: View {
    let model: EditModel
    let seq: Int
    let section: String
    let back: () -> Void
    let tokens: Tokens
    @State private var focused = false

    var body: some View {
        KitField(
            placeholder: "Name", text: Binding(get: { model.naming?.text ?? "" }, set: { model.naming?.text = $0 }),
            focus: $focused, spoken: "Name of this step", tokens: tokens
        )
        .padding(.leading, -Scale.Space.s)
        .onAppear { focused = true }
        .onChange(of: focused) { _, on in if !on { end(save: true) } }
        .onDisappear { end(save: true) }
        .onSubmit {
            end(save: true)
            back()
        }
        .onExitCommand {
            end(save: false)
            back()
        }
    }

    /// Another step's field may be the open one by now.
    private func end(save: Bool) {
        if model.naming?.seq == seq, model.naming?.section == section { model.endNaming(save: save) }
    }
}

private struct StepPreview: ViewModifier {
    let model: EditModel
    let seq: Int?
    @State private var over = false
    /// What was asked for here; `seq` may be another by the time the pointer leaves.
    @State private var shown: Int?

    func body(content: Content) -> some View {
        content
            .onHover {
                over = $0
                if !$0 { end() }
            }
            // The pointer rests first: on its way down the list it shows nothing.
            .task(id: over) {
                guard over, let seq, (try? await Task.sleep(for: .milliseconds(150))) != nil else { return }
                shown = seq
                model.hover(.step(seq))
            }
            .onDisappear(perform: end)
    }

    private func end() {
        if let shown, model.hovering == .step(shown) { model.hover(nil) }
        shown = nil
    }
}

extension View {
    /// Shows a History step on the photo while the pointer rests here; nil for one that is not to be shown.
    fileprivate func stepPreview(_ model: EditModel, _ seq: Int?) -> some View {
        modifier(StepPreview(model: model, seq: seq))
    }
}
