// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's pieces of a trip's flow from card to freed card (`design/BRAND.md`): the step bar and the buttons that lead
// on, and the plan, progress and result of a step's job. What is next comes from the core's `TripStatus`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.JobProgress
import struct RawflowProtocol.TripStatus
import struct RawflowProtocol.TripStatusReq
import SwiftUI

// MARK: - The step bar

/// A trip's bar in one line, always the same height: its name, its steps, the next step's button and one link. Where the
/// room is short the name goes first, then the words of the steps that are not the current one, the link (its step can
/// still be clicked) and at last those steps' icons.
struct TripBar: View {
    static let height = ToastPile.stepBar
    let app: AppModel
    /// nil leaves the bar empty at its height.
    let trip: TripStatusReq?
    /// False where the view under it has the main button.
    var buttons = true
    let tokens: Tokens

    var body: some View {
        let status = trip.flatMap(app.flow.status)
        let error = trip.flatMap { app.flow.errors[$0] }
        ZStack(alignment: .leading) {
            if let status {
                ViewThatFits(in: .horizontal) {
                    line(status, name: true)
                    line(status)
                    line(status, name: true, detail: .icons)
                    line(status, detail: .icons)
                    line(status, detail: .icons, link: false)
                    line(status, detail: .dots, link: false)
                }
                // Another trip's bar is there at once; only a trip's own progress is drawn.
                .id(trip)
            } else if let error {
                AlertLine(tokens: tokens, text: error, action: KitAction("Try again") { app.flow.changed() })
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .loading(trip != nil && status == nil && error == nil, label: "Reading the trip…") {
            Skeleton(tokens: tokens).frame(maxWidth: 420).frame(height: Scale.Space.l)
                .frame(maxHeight: .infinity)
        }
        .padding(.horizontal, Scale.Space.m)
        .frame(height: Self.height)
        .font(.scale(.label))
        .foregroundStyle(tokens(.text))
        .readsTrip(app, trip)
    }

    private func line(
        _ s: TripStatus, name: Bool = false, detail: StepBar.Detail = .words, link: Bool = true
    ) -> some View {
        HStack(spacing: Scale.Space.m) {
            if name { Text(verbatim: s.name).fontWeight(.semibold).lineLimit(1) }
            StepBar(marks: s.marks.filter { app.backingUpShown || !$0.step.backsUp }, detail: detail, tokens: tokens) { app.flow.open($0, s) }
            Spacer(minLength: 0)
            if let error = trip.flatMap({ app.flow.errors[$0] }) {
                // These marks are from before the last change, so they lead nowhere.
                Button("Try again") { app.flow.changed() }.kitButton(.secondary, tokens).fixedSize()
                    .help(Text(verbatim: "This may be out of date. \(error)"))
            } else if buttons { FlowButtons(app: app, status: s, link: link, tokens: tokens) }
        }
    }
}

extension View {
    /// Keeps `trip`'s status up to date while this view shows.
    func readsTrip(_ app: AppModel, _ trip: TripStatusReq?) -> some View {
        task(id: trip.map { FlowModel.Ask(trip: $0, turn: app.flow.turn) }) {
            if let trip { await app.flow.read(trip) }
        }
    }
}

/// The steps in a row, joined by lines that fill as steps are done. A click opens a step.
struct StepBar: View {
    /// What the steps that are not the current one show beside their dot.
    enum Detail { case words, icons, dots }

    let marks: [FlowMark]
    var detail = Detail.words
    let tokens: Tokens
    let open: (FlowStep) -> Void

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            ForEach(marks, id: \.step) { mark in
                if mark.step != marks.first?.step { segment(filled: before(mark)?.state == .done) }
                step(mark)
            }
        }
        .fixedSize()
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text("Steps of this trip"))
    }

    private func before(_ mark: FlowMark) -> FlowMark? {
        marks.firstIndex(of: mark).flatMap { $0 > 0 ? marks[$0 - 1] : nil }
    }

    private func segment(filled: Bool) -> some View {
        Rectangle().fill(tokens(.line))
            .overlay {
                Rectangle().fill(tokens(.success)).scaleEffect(x: filled ? 1 : 0, anchor: .leading)
                    .motion(.segment, value: filled)
            }
            .frame(width: Scale.Space.m, height: 2)
            .accessibilityHidden(true)
    }

    private func step(_ mark: FlowMark) -> some View {
        let current = mark.state == .current
        return Button { open(mark.step) } label: {
            HStack(spacing: Scale.Space.xs) {
                StepDot(state: mark.state, tokens: tokens)
                if detail != .dots || current {
                    Image(systemName: mark.step.symbol).foregroundStyle(tokens(current ? .text : .muted))
                }
                if detail == .words || current {
                    Text(verbatim: mark.step.label).fontWeight(current ? .semibold : .regular)
                        .foregroundStyle(tokens(mark.state == .later ? .muted : .text))
                    if let count = mark.count {
                        Text(verbatim: "\(count.done)/\(count.total)").numberRoll(count).foregroundStyle(tokens(.muted))
                    }
                }
            }
            .lineLimit(1)
            .padding(.horizontal, Scale.Space.xs)
            .frame(minHeight: UIPolicy.minimumTarget)
            .contentShape(.rect)
        }
        .ringButton(tokens)
        .help(Text(verbatim: mark.spoken))
        .accessibilityLabel(Text(verbatim: mark.spoken))
        .accessibilityAddTraits(current ? .isSelected : [])
    }
}

/// Later: hollow. Current: filled. Done: a ring with a tick that draws itself.
private struct StepDot: View {
    let state: FlowMark.State
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let done = state == .done
        let stroke = StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round)
        ZStack {
            Circle().fill(tokens(.accent)).opacity(state == .current ? 1 : 0)
            Circle().strokeBorder(tokens(done ? .success : state == .current ? .accent : .muted), lineWidth: 1.5)
            if policy.settings.reduceMotion {
                // It fades in without being drawn.
                if done { TickShape().stroke(tokens(.success), style: stroke).transition(policy.fade) }
            } else {
                TickShape().trim(from: 0, to: done ? 1 : 0).stroke(tokens(.success), style: stroke)
                    .motion(.tick, value: done)
            }
        }
        .frame(width: Scale.Text.heading.rawValue, height: Scale.Text.heading.rawValue)
        .motion(.standard, value: state)
        .accessibilityHidden(true)
    }
}

/// Where a trip stands, under its name in the folder list. Without room for both, the second shows its symbol alone.
struct TripChips: View {
    let chips: [TripChip]
    /// On the picked row's accent.
    let on: Bool
    let tokens: Tokens

    var body: some View {
        ViewThatFits(in: .horizontal) {
            line(words: chips.count)
            line(words: 1)
        }
    }

    private func line(words: Int) -> some View {
        HStack(spacing: Scale.Space.xs) {
            ForEach(Array(chips.enumerated()), id: \.offset) { i, chip in
                HStack(spacing: Scale.Space.xs) {
                    Image(systemName: chip.symbol).foregroundStyle(tokens(on ? .onAccent : chip.tone))
                    if i < words { Text(verbatim: chip.label).monospacedDigit() }
                }
                .padding(.horizontal, Scale.Space.xs)
                .overlay {
                    RoundedRectangle(cornerRadius: Scale.Radius.small)
                        .strokeBorder(tokens(on ? .onAccent : .muted).opacity(0.5))
                }
                .help(Text(verbatim: chip.label))
            }
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(on ? .onAccent : .text))
        .lineLimit(1)
        .fixedSize()
    }
}

/// The step the core says is next, as the main button, and its other offer as a link.
struct FlowButtons: View {
    let app: AppModel
    let status: TripStatus
    /// Straight after an export: "Continue editing" when photos are left.
    var afterExport = false
    var link = true
    let tokens: Tokens

    var body: some View {
        HStack(spacing: Scale.Space.m) {
            if let next = status.nextButton(afterExport: afterExport), !here(next) {
                Button { app.flow.open(next.target, status) } label: { NextLabel(next.label) }.kitButton(.primary, tokens)
            } else if status.next == .done {
                NoticeLine(.success, "This trip is complete", tokens)
            }
            if link, let also = status.alsoButton, !here(also) {
                Button(also.label) { app.flow.open(also.target, status) }.kitButton(.link, tokens)
            }
        }
        .fixedSize()
    }

    /// It leads to Edit, and Edit is open.
    private func here(_ button: FlowButton) -> Bool { button.target == .step(.edit) && app.view == .edit }
}

/// "Back up exports" with an arrow.
struct NextLabel: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            Text(verbatim: text)
            Image(systemName: "arrow.right").accessibilityHidden(true)
        }
    }
}

// MARK: - A step's job

extension View {
    func boxed(_ tokens: Tokens) -> some View {
        padding(Scale.Space.m)
            .frame(maxWidth: .infinity, alignment: .leading)
            .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
    }

    func muted(_ tokens: Tokens) -> some View { foregroundStyle(tokens(.muted)) }

    /// Sets `ran` once the pane has shown its job at work. A pane is made anew on each visit, so an old result has it false.
    func notes(_ running: Bool, _ ran: Binding<Bool>) -> some View {
        onChange(of: running, initial: true) { if running { ran.wrappedValue = true } }
    }
}

/// "Copying…  84 of 212", a bar and Cancel; before the first progress event the bar is empty.
struct RunningLine: View {
    let app: AppModel
    let tokens: Tokens
    let label: String
    /// What is counted: "74 of 240 files".
    var unit = ""
    /// Said in place of the job's own count: "74 of 240".
    var counted: String?
    /// Names the file being worked on under the bar.
    var file = false
    let job: Int?
    /// Cancel was asked and the job is stopping.
    var stopping = false
    var cancelLabel = "Cancel"
    let cancel: () -> Void
    /// The tray drops the job just before its result arrives; the bar stays where it was.
    @State private var last: JobProgress?

    var body: some View {
        let live = job.flatMap { app.jobs[$0] }
        let progress = live ?? last
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.m) {
                Text(verbatim: label).lineLimit(1).truncationMode(.middle).help(Text(verbatim: label))
                Spacer()
                if let progress {
                    Text(verbatim: (counted ?? Navigation.count(progress)) + unit).numberRoll(progress.done).muted(tokens)
                }
                Button(cancelLabel, action: cancel).kitButton(.secondary, tokens, busy: job == nil || stopping)
            }
            ProgressView(value: Double(progress?.done ?? 0), total: Double(max(progress?.total ?? 1, 1)))
                .tint(tokens(.info))
                .motion(.standard, value: progress?.done)
                .accessibilityLabel(Text(verbatim: label))
            if file {
                Text(verbatim: progress?.current ?? " ").font(.scale(.caption)).muted(tokens)
                    .lineLimit(1).truncationMode(.middle)
            }
        }
        .boxed(tokens)
        .onChange(of: live, initial: true) { if let live { last = live } }
    }
}

/// A message with the one action that helps.
struct AlertLine: View {
    let tokens: Tokens
    var kind = NoticeKind.error
    let text: String
    var busy = false
    var action: KitAction?

    var body: some View {
        HStack(spacing: Scale.Space.m) {
            NoticeLine(kind, text, tokens).fixedSize(horizontal: false, vertical: true)
            if let action { Button(action.label, action: action.run).kitButton(.secondary, tokens, busy: busy) }
        }
    }
}

/// The step's good news. The tick draws itself when the job ended in this pane (`draws`); a result that is only looked
/// at again has it there at once.
struct SuccessLine: View {
    let tokens: Tokens
    let text: String
    let draws: Bool

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            SuccessMark(tokens: tokens, size: Scale.Space.xl)
                .transaction { if !draws { $0.animation = nil } }
            Text(verbatim: text)
        }
    }
}

/// Files, one a line, in a box that scrolls once it is tall.
struct FileList: View {
    let tokens: Tokens
    let lines: [String]
    var maxHeight: CGFloat = 160
    private let row: CGFloat = 20

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    Text(verbatim: line).font(.scale(.label)).lineLimit(1).truncationMode(.middle)
                        .help(Text(verbatim: line))
                        .frame(maxWidth: .infinity, minHeight: row, maxHeight: row, alignment: .leading)
                }
            }
            .padding(.horizontal, Scale.Space.m)
            .padding(.vertical, Scale.Space.xs)
        }
        .frame(height: min(CGFloat(lines.count) * row + Scale.Space.s, maxHeight))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
    }
}

/// A read-only plan in a box that keeps its height: `empty` before there is one, a skeleton while the first is read, and
/// while a plan is read again the last one, dimmed after 200 ms so quick answers do not flicker.
struct PlanBox<Plan, Content: View>: View {
    let plan: CardPlan<Plan>
    let checking: Bool
    let label: String
    let empty: String
    let lines: Int
    let tokens: Tokens
    let retry: () -> Void
    @ViewBuilder let content: (Plan) -> Content
    @State private var stage = LoadPhase.Stage.hidden

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            switch plan {
            case .none: Text(verbatim: empty).muted(tokens)
            case .checking: EmptyView()
            case .failed(let text):
                AlertLine(tokens: tokens, text: text, busy: checking, action: KitAction("Try again", run: retry))
            case .ready(let plan): content(plan).opacity(stage == .hidden ? 1 : 0.5)
            }
        }
        .frame(maxWidth: .infinity, minHeight: CGFloat(lines) * 20, alignment: .leading)
        .loading(plan.checking, label: label) { SkeletonText(tokens: tokens, lines: lines) }
        .boxed(tokens)
        .loadStage(checking && plan.value != nil, $stage)
    }
}

/// One fact of a plan: "To  /Volumes/Backup".
struct PlanLine: View {
    let tokens: Tokens
    let name: String
    let value: String

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            Text(verbatim: name).muted(tokens).frame(width: 140, alignment: .leading)
            Text(verbatim: value).monospacedDigit().lineLimit(1).truncationMode(.middle).help(Text(verbatim: value))
        }
    }
}
