// SPDX-License-Identifier: GPL-3.0-or-later
// The Card view (S10 §2.7.8), the layout of the Tauri `views/Card.tsx` and `views/card/`: a stepper over the four
// steps, Import → Cull → Back up → Free card, and the step's pane under it. The state is `CardModel`
// (`AppModel+Card.swift`). Looks, motion and loaders come from the kit (`design/BRAND.md`). Text from data uses
// `Text(verbatim:)`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.BackupPlan
import struct RawflowProtocol.BackupReport
import struct RawflowProtocol.CardFreePlan
import struct RawflowProtocol.CullReport
import enum RawflowProtocol.Flag
import struct RawflowProtocol.FreeResult
import enum RawflowProtocol.RowTag
import struct RawflowProtocol.TripsImportResult
import struct RawflowProtocol.TripImport
import SwiftUI

struct CardView: View {
    @Bindable var app: AppModel
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        @Bindable var m = app.card
        VStack(spacing: 0) {
            header(m)
            Divider().overlay(Rectangle().fill(tokens(.line)))
            VStack(spacing: 0) {
                ScrollView {
                    pane(m)
                        .frame(maxWidth: m.step == .cull ? .infinity : 760, alignment: .leading)
                        .padding(Scale.Space.xl)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .id(m.step)
                .entering(policy, animated: startedByPointer)
            }
            // The saved card is looked for before a step is shown, so the view does not jump from Import to a later one.
            .loading(m.restoring, label: "Looking for the last card…") {
                SkeletonCard(tokens: tokens, lines: 3).frame(maxWidth: 760).padding(Scale.Space.xl)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .font(.scale(.body))
        .background(tokens(.bg))
        .foregroundStyle(tokens(.text))
        .task { await m.loadRun() }
    }

    /// Which trips the steps act on. It sits in the header's row, so when a continued card's line goes, nothing moves.
    @ViewBuilder private func trips(_ m: CardModel) -> some View {
        if m.restored, let src = m.src {
            let text = "Continuing the card from \(src): \(m.shoots.joined(separator: ", "))."
            HStack(spacing: Scale.Space.m) {
                NoticeLine(.info, text, tokens).lineLimit(1).truncationMode(.middle).help(Text(verbatim: text))
                Button("Start a new card") { policy.byPointer(.standard) { m.startNew() } }.kitButton(.secondary, tokens)
            }
            .transition(.identity)
        } else {
            Text(verbatim: m.tripsLine).muted(tokens).lineLimit(1).truncationMode(.tail)
                .help(Text(verbatim: m.tripsLine))
                .transition(.identity)
        }
    }

    // MARK: Header and stepper

    private func header(_ m: CardModel) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.m) {
                PageTitle("Card", tokens)
                trips(m)
                Spacer()
                if let next = m.next {
                    Button { policy.byPointer(.standard) { m.step = next } } label: { NextLabel("Next: \(next.label)") }
                        .kitButton(.secondary, tokens)
                }
            }
            .frame(minHeight: 28)  // the button's height, so the header keeps its own when it has none
            HStack(spacing: Scale.Space.xs) {
                ForEach(CardStep.allCases, id: \.self) { s in
                    stepButton(m, s)
                    if s != .free {
                        Rectangle().fill(tokens(m.finished.contains(s) ? .success : .line)).frame(width: 32, height: 1)
                    }
                }
            }
            .motion(.standard, value: m.finished)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text("Card steps"))
        }
        .padding(.horizontal, Scale.Space.l)
        .padding(.vertical, Scale.Space.m)
        .background(tokens(.surface))
        .allowsHitTesting(!m.restoring)
    }

    /// The current step is filled with the accent, a finished one carries a check, the next one says so.
    private func stepButton(_ m: CardModel, _ s: CardStep) -> some View {
        let current = m.step == s
        let done = m.finished.contains(s)
        let ring: Token = current ? .accent : done ? .success : .line
        return Button { policy.byPointer(.standard) { m.step = s } } label: {
            HStack(spacing: Scale.Space.s) {
                ZStack {
                    Circle().fill(current || done ? tokens(ring) : .clear)
                    Circle().stroke(tokens(ring), lineWidth: 1)
                    if done {
                        Image(systemName: "checkmark").fontWeight(.bold).foregroundStyle(tokens(.onAccent))
                            .transition(policy.grow(from: .center))
                    } else {
                        Text(verbatim: "\(s.rawValue + 1)").fontWeight(.semibold)
                            .foregroundStyle(tokens(current ? .onAccent : .muted))
                    }
                }
                .font(.scale(.caption))
                .frame(width: 20, height: 20)
                Text(verbatim: s.label).fontWeight(current ? .semibold : .regular)
                if s == m.next { Text("next").font(.scale(.caption)).foregroundStyle(tokens(.accent)) }
            }
            .padding(.horizontal, Scale.Space.s)
            .padding(.vertical, Scale.Space.xs)
            .background(current ? tokens(.bg) : .clear, in: .rect(cornerRadius: Scale.Radius.medium))
            .contentShape(.rect)
        }
        .ringButton(tokens, cornerRadius: Scale.Radius.medium)
        .accessibilityLabel(Text(verbatim: done ? "\(s.label), finished" : s.label))
        .accessibilityAddTraits(current ? .isSelected : [])
    }

    @ViewBuilder private func pane(_ m: CardModel) -> some View {
        switch m.step {
        case .import: ImportPane(m: m, app: app, tokens: tokens)
        case .cull: CullPane(m: m, app: app, tokens: tokens)
        case .backup: BackupPane(m: m, app: app, tokens: tokens)
        case .free: FreePane(m: m, app: app, tokens: tokens)
        }
    }
}

// MARK: - Shared parts (Tauri `card/parts.tsx`)

private extension UIPolicy {
    /// Makes the change with a tier's motion for a click, and at once for a key. Call it straight from the action.
    @MainActor func byPointer(_ motion: Motion, _ change: () -> Void) {
        if startedByPointer { withMotion(motion, change) } else { change() }
    }
}

private extension View {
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

    /// Fades in where parts of a pane take turns. What leaves goes at once, so the two never overlap.
    func entering(_ policy: UIPolicy, animated: Bool = true) -> some View {
        transition(.asymmetric(insertion: animated ? policy.fade : .identity, removal: .identity))
    }
}

/// "Next: Cull" with an arrow.
private struct NextLabel: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        HStack(spacing: Scale.Space.xs) {
            Text(verbatim: text)
            Image(systemName: "arrow.right").accessibilityHidden(true)
        }
    }
}

/// "Copying…  84 of 212", a bar and Cancel; before the first progress event the bar is empty.
private struct RunningLine: View {
    let app: AppModel
    let tokens: Tokens
    let label: String
    let job: Int?
    let cancel: () -> Void

    var body: some View {
        let progress = job.flatMap { app.jobs[$0] }
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.m) {
                Text(verbatim: label).lineLimit(1).truncationMode(.middle).help(Text(verbatim: label))
                Spacer()
                if let progress {
                    Text(verbatim: "\(progress.done) of \(progress.total)").monospacedDigit().muted(tokens)
                }
                Button("Cancel", action: cancel).kitButton(.secondary, tokens, busy: job == nil)
            }
            ProgressView(value: Double(progress?.done ?? 0), total: Double(max(progress?.total ?? 1, 1)))
                .tint(tokens(.info))
                .motion(.standard, value: progress?.done)
        }
        .boxed(tokens)
    }
}

/// A message with the one action that helps.
private struct AlertLine: View {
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
private struct SuccessLine: View {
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
private struct FileList: View {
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
private struct PlanBox<Plan, Content: View>: View {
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
private struct PlanLine: View {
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

/// A text field in the theme's colours, with the focus ring.
private struct Field: View {
    let placeholder: LocalizedStringKey
    @Binding var text: String
    let tokens: Tokens
    @FocusState private var focused: Bool

    var body: some View {
        TextField(placeholder, text: $text)
            .textFieldStyle(.plain)
            .focused($focused)
            .padding(.horizontal, Scale.Space.s)
            .frame(minHeight: UIPolicy.minimumTarget)
            .background(tokens(.surface), in: .rect(cornerRadius: Scale.Radius.small))
            .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
            .overlay { FocusRingShape(on: focused, tokens: tokens) }
    }
}

// MARK: - 1 Import (Tauri `card/Import.tsx`, `card/Trips.tsx`)

private struct ImportPane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens
    @State private var ran = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            switch m.importRun {
            case .idle:
                VStack(alignment: .leading, spacing: Scale.Space.m) { plan }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .loading(m.importPlan.checking, label: "Reading the card…") { TripsSkeleton(tokens: tokens) }
            case .running(let job):
                VStack(alignment: .leading, spacing: Scale.Space.m) {
                    RunningLine(
                        app: app, tokens: tokens, label: "Copying from \(m.sent?.src ?? m.src ?? "")…", job: job
                    ) { m.cancel(job) }
                    Text("Cancel keeps what is copied; importing again copies only the rest.").muted(tokens)
                }
                .entering(policy, animated: startedByPointer)
            case .done(let res):
                ImportResult(m: m, res: res, draws: ran, tokens: tokens).entering(policy)
            case .failed(let text):
                VStack(spacing: Scale.Space.m) {
                    StateCard(
                        tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                        title: "The import stopped", message: text,
                        action: m.sent.map { sent in KitAction("Try again") { Task { await m.copy(sent) } } })
                    HStack(spacing: Scale.Space.s) {
                        if m.importPlan.value != nil {
                            Button("Back to the trips") { m.backToTrips() }.kitButton(.secondary, tokens)
                        }
                        chooseAnother
                    }
                }
                .entering(policy)
            }
        }
        .motion(.standard, value: m.importRun.phase)
        .notes(m.importRun.running, $ran)
    }

    /// By id, not by place: a merged row is still drawn while it fades out, when its place may be past the end.
    private func binding(_ r: EditableTrip) -> Binding<EditableTrip> {
        Binding(
            get: { m.rows.first { $0.id == r.id } ?? r },
            set: { new in if let i = m.rows.firstIndex(where: { $0.id == r.id }) { m.rows[i] = new } })
    }

    private var chooseAnother: some View {
        Button("Choose another folder…") { m.chooseCard() }.kitButton(.secondary, tokens)
    }

    @ViewBuilder private var plan: some View {
        switch m.importPlan {
        case .none:
            StateCard(
                tokens: tokens, icon: "sdcard", title: "Insert the card",
                message: "Then choose its folder, usually the card itself with a DCIM folder inside.",
                action: KitAction("Choose card folder…") { m.chooseCard() })
            Text("rawflow splits the card into trips by date. You name them, then the photos are copied into one folder per trip, checked by hash, and appear in Library. The card is not changed.")
                .muted(tokens)
        case .checking: EmptyView()
        case .failed(let text):
            VStack(spacing: Scale.Space.m) {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The card could not be read", message: text,
                    action: m.src.map { src in KitAction("Try again") { Task { await m.read(src) } } })
                chooseAnother
            }
        case .ready(let already):
            if m.rows.isEmpty {
                StateCard(
                    tokens: tokens, icon: already > 0 ? "checkmark.circle" : "photo.on.rectangle",
                    title: already > 0 ? "Nothing new on this card" : "No photos here",
                    message: already > 0
                        ? "Everything on it is already imported (\(CardModel.plural(already, "file")))."
                        : "No photos or videos were found in \(m.src ?? "").",
                    action: KitAction("Choose another folder…") { m.chooseCard() })
            } else {
                trips(already)
            }
        }
    }

    @ViewBuilder private func trips(_ already: Int) -> some View {
        HStack(spacing: Scale.Space.s) {
            // Rolls only inside an animated change: a merge that was clicked.
            Text(verbatim: "This card holds \(CardModel.plural(m.rows.count, "trip"))")
                .font(.scale(.heading)).monospacedDigit().contentTransition(.numericText())
            if already > 0 {
                Text(verbatim: "\(CardModel.plural(already, "file")) already imported").muted(tokens)
            }
        }
        VStack(spacing: 0) {
            ForEach(m.rows) { r in
                VStack(spacing: 0) {
                    if r.id != m.rows.first?.id { Divider().overlay(Rectangle().fill(tokens(.line))) }
                    TripRowView(m: m, row: binding(r), tokens: tokens)
                }
                .transition(policy.fade)
            }
        }
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        .onChange(of: m.rows) { Task { await m.refreshRows() } }
        HStack(spacing: Scale.Space.s) {
            Text(verbatim: "Into: \(m.root)").lineLimit(1).truncationMode(.middle).help(m.root)
            Button("Change…") { m.changeRoot() }.kitButton(.secondary, tokens)
        }
        HStack(spacing: Scale.Space.s) {
            let n = m.rows.filter(\.include).count
            Button { Task { await m.importSelected() } } label: {
                Text(verbatim: "Import \(CardModel.plural(n, "trip"))").monospacedDigit()
            }
            .kitButton(.primary, tokens, busy: m.importing)
            .disabled(m.problem != nil || m.merging != nil)
            chooseAnother.disabled(m.importing)
        }
        // Always a line high, so a problem that comes and goes while a name is typed moves nothing.
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            if let problem = m.problem {
                if problem.alert {
                    AlertLine(tokens: tokens, text: problem.text)
                } else {
                    Text(verbatim: problem.text).muted(tokens)
                }
            }
            if let text = m.rowsError {
                AlertLine(
                    tokens: tokens, text: text, action: KitAction("Try again") { Task { await m.refreshRows() } })
            }
        }
        .frame(minHeight: 28, alignment: .leading)
    }
}

/// The trips to come: the heading, three rows and the buttons, in their places.
private struct TripsSkeleton: View {
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            Skeleton(tokens: tokens).frame(width: 180, height: Scale.Text.heading.rawValue)
            VStack(spacing: 0) {
                ForEach(0..<3, id: \.self) { _ in
                    SkeletonRow(tokens: tokens, height: 72).padding(.horizontal, Scale.Space.m)
                }
            }
            .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
            Skeleton(tokens: tokens).frame(width: 260, height: 28)
        }
    }
}

/// A planned trip: its tick and name, then its days, what it holds and what the import will do with it.
private struct TripRowView: View {
    let m: CardModel
    @Binding var row: EditableTrip
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let i = m.rows.firstIndex { $0.id == row.id } ?? 0
        HStack(alignment: .top, spacing: Scale.Space.s) {
            Toggle("Import this trip", isOn: $row.include)
                .labelsHidden()
                .tint(tokens(.accent))
                .frame(minWidth: UIPolicy.minimumTarget, minHeight: UIPolicy.minimumTarget)
                .accessibilityLabel(Text(verbatim: "Import the trip of \(row.when)"))
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                Field(placeholder: "Trip name", text: $row.name, tokens: tokens)
                    .accessibilityLabel(Text(verbatim: "Name of the trip of \(row.when)"))
                HStack(spacing: Scale.Space.s) {
                    Text(verbatim: row.when).frame(width: 160, alignment: .leading)
                    Text(verbatim: counts).frame(minWidth: 140, alignment: .leading)
                    if i < m.tags.count { HintChip(Self.words(m.tags[i]), tokens) }
                }
                .font(.scale(.label))
                .monospacedDigit()
                .lineLimit(1)
                .muted(tokens)
                .frame(height: UIPolicy.minimumTarget)
            }
            Button("Merge with next") {
                let clicked = startedByPointer
                Task {
                    await m.mergeNext(i) { change in
                        if clicked { policy.withMotion(.exit, change) } else { change() }
                    }
                }
            }
            .kitButton(.secondary, tokens, busy: m.merging == row.id)
            .disabled(i == m.rows.count - 1 || m.merging != nil || m.importing)
            .accessibilityLabel(Text(verbatim: "Merge with next (\(row.when))"))
        }
        .padding(Scale.Space.s)
        .hoverRow(tokens)
    }

    private var counts: String {
        CardModel.plural(row.photos, "photo") + (row.videos > 0 ? ", \(CardModel.plural(row.videos, "video"))" : "")
    }

    private static func words(_ t: RowTag) -> String {
        switch t {
        case .alreadyImported: "already imported"
        case .addsToExisting: "adds to existing trip"
        case .newTrip: "new trip"
        }
    }
}

private struct ImportResult: View {
    let m: CardModel
    let res: TripsImportResult
    let draws: Bool
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let rep = res.report
        let nothingNew = !rep.cancelled && res.trips.allSatisfy { $0.folder == nil }
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            if rep.cancelled {
                NoticeLine(.info, "Stopped; importing again copies only the rest.", tokens)
            } else if nothingNew {
                NoticeLine(.info, "Nothing new to import from this card.", tokens)
            } else {
                SuccessLine(tokens: tokens, text: "Imported \(CardModel.plural(rep.trips.count, "trip")).", draws: draws)
            }
            if let a = res.auto {
                Text(verbatim: "Auto look: \(CardModel.plural(a.decided, "photo"))" + (a.failed > 0 ? ", \(a.failed) failed" : ""))
                    .muted(tokens)
            }
            ForEach(rep.trips, id: \.name) { trip($0) }
            if rep.cancelled, let sent = m.sent {
                Button("Import again") { Task { await m.copy(sent) } }.kitButton(.primary, tokens)
            } else if nothingNew {
                Button("Choose another folder…") { m.chooseCard() }.kitButton(.primary, tokens)
            } else {
                Button { policy.byPointer(.standard) { m.step = .cull } } label: { NextLabel("Next: Cull") }
                    .kitButton(.primary, tokens)
            }
        }
    }

    private func trip(_ t: TripImport) -> some View {
        let r = t.report
        return VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(spacing: Scale.Space.m) {
                Text(verbatim: t.name).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
                    .help(Text(verbatim: t.name))
                Spacer()
                if let folder = res.trips.first(where: { $0.name == t.name })?.folder {
                    Button("Open in Library") { m.openInLibrary(folder) }.kitButton(.secondary, tokens)
                        .accessibilityLabel(Text(verbatim: "Open \(t.name) in Library"))
                }
            }
            .frame(minHeight: 28)
            if t.complete {
                PlanLine(tokens: tokens, name: "Imported", value: "\(CardModel.plural(r.imported, "photo")) (\(CardModel.bytes(r.bytesCopied)))")
                PlanLine(tokens: tokens, name: "Already imported", value: "\(r.alreadyImported)")
                PlanLine(tokens: tokens, name: "RAW + JPEG pairs", value: "\(r.jpegPairs)")
            } else {
                NoticeLine(.info, "Stopped after \(CardModel.plural(r.imported, "photo")); importing again copies the rest.", tokens)
            }
            if r.videos > 0 {
                PlanLine(tokens: tokens, name: "Videos", value: "\(r.videos) (counted; copied only when you back up with videos)")
            }
            if !r.conflicts.isEmpty {
                let one = r.conflicts.count == 1
                AlertLine(
                    tokens: tokens, kind: .warning,
                    text: "\(CardModel.plural(r.conflicts.count, "file")) \(one ? "has" : "have") the same name as an imported photo but different content and \(one ? "was" : "were") not imported:")
                FileList(tokens: tokens, lines: r.conflicts)
            }
        }
        .boxed(tokens)
    }
}

// MARK: - 2 Cull (Tauri `card/Cull.tsx`)

private struct CullPane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens
    @State private var ran = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            HStack(spacing: Scale.Space.m) {
                Button("Suggest rejects") { Task { await m.suggest() } }
                    .kitButton(m.cullRun.idle || m.cullRun.running ? .primary : .secondary, tokens, busy: m.cullRun.running)
                    .disabled(m.busy)
                Text("Finds soft, blurry and eyes-closed shots, and the best of each burst.").muted(tokens)
            }
            if case .running(let job) = m.cullRun {
                RunningLine(app: app, tokens: tokens, label: "Looking at photos…", job: job) { m.cancel(job) }
                    .frame(maxWidth: 760)
                    .entering(policy, animated: startedByPointer)
            }
            if let rep = m.report { report(rep).entering(policy) }
            if m.reviewing { review.entering(policy) }
            if let c = m.confirmed { confirmed(c).entering(policy) }
            if let text = m.cullRun.error {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The photos could not be looked at", message: text,
                    action: KitAction("Try again") { Task { await m.suggest() } })
                .entering(policy)
            }
        }
        .motion(.standard, value: m.cullRun.phase)
        .motion(.standard, value: m.confirmed == nil)
        .notes(m.cullRun.running || m.busy, $ran)
        .sheet(isPresented: Binding(get: { m.details != nil }, set: { if !$0 { m.details = nil } })) { details }
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Photos that could not be looked at", tokens)
            FileList(tokens: tokens, lines: m.details ?? [], maxHeight: 240)
            HStack {
                Spacer()
                Button("Close") { m.details = nil }.kitButton(.primary, tokens).keyboardShortcut(.defaultAction)
            }
        }
        .padding(Scale.Space.xl)
        .frame(width: 480)
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .background(tokens(.bg))
    }

    private var nextStep: some View {
        Button { policy.byPointer(.standard) { m.step = .backup } } label: { NextLabel("Next: Back up") }
            .kitButton(.primary, tokens)
    }

    @ViewBuilder private func report(_ rep: CullReport) -> some View {
        if rep.cancelled { NoticeLine(.info, "Stopped; the photos looked at so far are shown.", tokens) }
        if !rep.failed.isEmpty {
            HStack(spacing: Scale.Space.m) {
                NoticeLine(
                    .warning, "\(CardModel.plural(rep.failed.count, "photo")) could not be looked at. The rest were.", tokens)
                Button("Show details") { m.details = rep.failed.map(CardModel.rowText) }.kitButton(.link, tokens)
                Button("Try again") { Task { await m.suggest() } }.kitButton(.secondary, tokens)
            }
        }
        if m.list.isEmpty && rep.failed.isEmpty {
            SuccessLine(tokens: tokens, text: "No photo looks soft or blurry. Every photo is kept.", draws: ran)
            nextStep
        }
    }

    @ViewBuilder private func confirmed(_ c: (n: Int, bad: [String])) -> some View {
        if c.n > 0 || c.bad.isEmpty {
            SuccessLine(
                tokens: tokens, text: "\(CardModel.plural(c.n, "photo")) marked Rejected. Rejects only hide photos.",
                draws: ran)
        }
        if !c.bad.isEmpty {
            AlertLine(
                tokens: tokens, text: "\(c.n > 0 ? "Some" : "The") photos could not be marked:", busy: m.busy,
                action: KitAction("Try again") { Task { await m.confirmRejects() } })
            FileList(tokens: tokens, lines: c.bad)
        }
        nextStep
    }

    @ViewBuilder private var review: some View {
        Text(verbatim: "\(CardModel.plural(m.list.count, "suggested reject")): untick any you want to keep, then Confirm. Nothing is deleted.")
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 160), spacing: Scale.Space.s)], spacing: Scale.Space.s) {
            ForEach(m.list) { CullTile(m: m, s: $0, tokens: tokens) }
        }
        Text("Click a photo to untick or tick it. P keeps, X rejects, U clears.").muted(tokens)
        // Always there, so the first note does not push Confirm down.
        Group {
            if let note = m.note {
                AlertLine(
                    tokens: tokens, kind: note.retry == nil ? .info : .error, text: note.text,
                    action: note.retry.map { r in KitAction("Try again") { Task { await m.flag(r.photo, r.flag) } } })
            }
        }
        .frame(minHeight: 28, alignment: .leading)
        Button { Task { await m.confirmRejects() } } label: {
            // Rolls only inside an animated change: a clicked tick, never P.
            Text(verbatim: "Confirm \(CardModel.plural(m.ticked.count, "reject"))")
                .monospacedDigit().contentTransition(.numericText())
        }
        .kitButton(.primary, tokens, busy: m.busy)
        .disabled(m.ticked.isEmpty)
    }
}

/// One suggestion: its thumbnail, the file name and the state as text. A click animates its tick; P, X and U do not.
private struct CullTile: View {
    let m: CardModel
    let s: Suggested
    let tokens: Tokens
    @FocusState private var focused: Bool
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let on = !m.unticked.contains(s.hash)
        let shape = RoundedRectangle(cornerRadius: Scale.Radius.medium)
        Button { policy.byPointer(.fast) { m.toggle(s.hash) } } label: {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                FadeImage(
                    image: m.thumbs[s.hash], failed: m.thumbsFailed.contains(s.hash), cornerRadius: .zero, tokens: tokens)
                HStack(spacing: Scale.Space.xs) {
                    Text(verbatim: s.name).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    // A fade, not a symbol effect: that could run without an animated change, so for P too.
                    Image(systemName: "square").foregroundStyle(tokens(.muted))
                        .overlay {
                            Image(systemName: "checkmark.square.fill").foregroundStyle(tokens(.accent))
                                .opacity(on ? 1 : 0)
                        }
                }
                .padding(.horizontal, Scale.Space.s)
                Label { Text(verbatim: "Suggested reject: \(s.reason)") } icon: { Image(systemName: "sparkles") }
                    .font(.scale(.caption)).muted(tokens)
                    .lineLimit(2, reservesSpace: true)
                    .padding(.horizontal, Scale.Space.s)
                    .padding(.bottom, Scale.Space.s)
            }
            .background(tokens(.surface))
            .clipShape(shape)
            .overlay { shape.strokeBorder(tokens(on ? .accent : .line), lineWidth: on ? 2 : 1) }
        }
        .kitButton(.tile, tokens)
        // The kit's tile has no ring, but P, X and U act on the focused one.
        .focused($focused)
        .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: Scale.Radius.medium) }
        .accessibilityLabel(Text(verbatim: "\(s.name): \(s.reason)"))
        .accessibilityValue(Text(verbatim: on ? "ticked" : "unticked"))
        .help(Text(verbatim: "\(s.name): \(s.reason)"))
        .task { await m.thumb(s.hash) }
        .onKeyPress { press in
            switch press.characters {
            case "p": flag(.pick)
            case "x": flag(.reject)
            case "u": flag(.none)
            default: return .ignored
            }
            return .handled
        }
        .contextMenu {
            Button("Keep (P)") { flag(.pick) }
            Button("Reject (X)") { flag(.reject) }
            Button("Clear flag (U)") { flag(.none) }
        }
    }

    private func flag(_ f: Flag) { Task { await m.flag(s, f) } }
}

// MARK: - 3 Back up (Tauri `card/Backup.tsx`)

private struct BackupPane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens
    @State private var ran = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            if case .running(let job) = m.backupRun {
                VStack(alignment: .leading, spacing: Scale.Space.m) {
                    RunningLine(app: app, tokens: tokens, label: "Copying and checking…", job: job) { m.cancel(job) }
                    Text("You can go to Edit; the backup keeps running and shows in the top bar. Cancel keeps what is checked; starting again does only the rest.")
                        .muted(tokens)
                }
                .entering(policy, animated: startedByPointer)
            }
            if let rep = m.backupRun.value { result(rep).entering(policy) }
            if let text = m.backupRun.error {
                HStack(spacing: Scale.Space.s) {
                    AlertLine(tokens: tokens, text: text, action: KitAction("Try again") { Task { await m.backup() } })
                    Button("Choose another destination") { m.backupRun = .idle }.kitButton(.secondary, tokens)
                }
                .entering(policy)
            }
            if !m.backupRun.running { choices.entering(policy) }
        }
        .motion(.standard, value: m.backupRun.phase)
        .notes(m.backupRun.running, $ran)
        .task(id: m.backupKey) { await m.readBackupPlan() }
    }

    /// The backup is finished: the way on is the main button, and backing up again is not.
    private var finished: Bool {
        guard let rep = m.backupRun.value else { return false }
        return rep.failed.isEmpty && !rep.cancelled
    }

    private func result(_ rep: BackupReport) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            if rep.cancelled { NoticeLine(.info, "Stopped; starting again does only the rest.", tokens) }
            if rep.verified > 0 || rep.failed.isEmpty {
                SuccessLine(tokens: tokens, text: "\(CardModel.plural(rep.verified, "photo")) copied and checked.", draws: ran)
            }
            if !rep.failed.isEmpty {
                AlertLine(
                    tokens: tokens, text: "\(rep.failed.count) failed:",
                    action: KitAction("Retry failed") { Task { await m.backup() } })
                FileList(tokens: tokens, lines: rep.failed.map(CardModel.rowText))
            }
            if finished {
                Button { policy.byPointer(.standard) { m.step = .free } } label: { NextLabel("Next: Free card") }
                    .kitButton(.primary, tokens)
                ForEach(m.importedTrips, id: \.folder) { t in
                    if let id = t.folder {
                        Button { m.exportTrip(id) } label: { NextLabel("Export \(t.name)") }.kitButton(.secondary, tokens)
                    }
                }
            }
        }
        .boxed(tokens)
    }

    @ViewBuilder private var choices: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            SectionLabel("Destination", tokens)
            Picker("Destination", selection: $m.dest) {
                Text("Folder on a drive").tag(CardModel.Dest.local)
                Text("rclone remote").tag(CardModel.Dest.remote)
            }
            .pickerStyle(.radioGroup)
            .horizontalRadioGroupLayout()
            .labelsHidden()
            .tint(tokens(.accent))
            // One row high for either choice.
            HStack(spacing: Scale.Space.s) {
                switch m.dest {
                case .local:
                    Button("Choose…") { m.chooseBackupFolder() }.kitButton(.secondary, tokens)
                    // Empty, not "No folder chosen", until the last destination has been looked up.
                    Text(verbatim: m.folder ?? (m.destLoaded ? "No folder chosen" : "")).muted(tokens)
                        .lineLimit(1).truncationMode(.middle).help(Text(verbatim: m.folder ?? ""))
                case .remote:
                    Field(placeholder: "name:", text: $m.remote, tokens: tokens)
                        .frame(width: 240)
                        .accessibilityLabel(Text("rclone remote name"))
                }
            }
            .frame(minHeight: 28)
            Text("Sync is not built yet: a remote here is one you set up with rclone.")
                .font(.scale(.label)).muted(tokens)
        }
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            SectionLabel("Include", tokens)
            HStack(spacing: Scale.Space.l) {
                Toggle("Rejects (into \"rejects/\")", isOn: $m.rejects)
                Toggle("Videos (into \"videos/\")", isOn: $m.videos)
            }
            .tint(tokens(.accent))
        }
        PlanBox(
            plan: m.backupPlan, checking: m.backupChecking, label: "Checking what is already backed up…",
            empty: "Choose a destination to see what will be copied.", lines: 4, tokens: tokens,
            retry: { m.backupAgain += 1 }, content: summary)
        Button { Task { await m.backup() } } label: {
            // The last plan's count while the next is read; the button cannot be pressed until then.
            Text(verbatim: m.backupPlan.value.map { "Back up \(CardModel.plural($0.selected, "photo"))" } ?? "Back up")
                .monospacedDigit()
        }
        .kitButton(finished ? .secondary : .primary, tokens, busy: m.backupChecking)
        .disabled((m.backupPlan.value?.selected ?? 0) == 0)
    }

    private func summary(_ p: BackupPlan) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            PlanLine(tokens: tokens, name: "To copy", value: "\(CardModel.plural(p.selected, "photo")), \(CardModel.bytes(p.bytes))")
            PlanLine(tokens: tokens, name: "To", value: p.dest)
            PlanLine(
                tokens: tokens, name: "Left out",
                value: "\(CardModel.plural(p.rejectsLeftOut, "reject")), \(CardModel.plural(p.videosLeftOut, "video"))")
            PlanLine(tokens: tokens, name: "Already backed up", value: "\(CardModel.plural(p.alreadyVerified, "photo")), checked")
        }
    }
}

// MARK: - 4 Free the card (Tauri `card/Free.tsx`)

private struct FreePane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens
    @FocusState private var cancelFocus: Bool
    @State private var ran = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            switch m.freeRun {
            case .idle: planView.entering(policy, animated: startedByPointer)
            case .running(let job):
                RunningLine(app: app, tokens: tokens, label: "Deleting…", job: job) { m.cancel(job) }
                    .entering(policy, animated: startedByPointer)
            case .done(let res): result(res).entering(policy)
            case .failed(let text):
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The card was not freed", message: text,
                    action: KitAction("Make a new plan") { m.newFreePlan() })
                .entering(policy)
            }
        }
        .motion(.standard, value: m.freeRun.phase)
        .notes(m.freeRun.running, $ran)
        .task(id: m.freeKey) { await m.readFreePlan() }
        .sheet(isPresented: Binding(get: { m.confirm != nil }, set: { if !$0 { m.confirm = nil } })) {
            if let p = m.confirm { confirmSheet(p) }
        }
    }

    @ViewBuilder private func result(_ res: FreeResult) -> some View {
        if !res.refused.isEmpty {
            NoticeLine(.error, "Something changed since the plan; nothing was deleted.", tokens)
            FileList(tokens: tokens, lines: res.refused.map { "\($0.cardPath): \($0.why)" })
            Button("Make a new plan") { m.newFreePlan() }.kitButton(.primary, tokens)
        } else {
            if res.cancelled { NoticeLine(.info, "Stopped.", tokens) }
            if !res.deleted.isEmpty || res.errors.isEmpty {
                SuccessLine(
                    tokens: tokens,
                    text: "Freed \(CardModel.bytes(res.bytes)): \(CardModel.plural(res.deleted.count, "file")) deleted.",
                    draws: ran)
            }
            if !res.errors.isEmpty {
                NoticeLine(.error, "\(CardModel.plural(res.errors.count, "file")) could not be deleted:", tokens)
                FileList(tokens: tokens, lines: res.errors.map { "\($0.cardPath): \($0.why)" })
            }
            Button("Done") { m.newFreePlan() }.kitButton(.primary, tokens)
        }
    }

    @ViewBuilder private var planView: some View {
        // Three lines hold the tallest summary: "Back up first" and, under it, "Show why".
        PlanBox(
            plan: m.freePlan, checking: m.freeChecking, label: "Checking what is backed up…", empty: "", lines: 3,
            tokens: tokens, retry: { m.freeAgain += 1 }, content: summary)
        Toggle("Also delete rejects that have no backup", isOn: $m.freeRejects).tint(tokens(.accent))
        Button("Free card…") { Task { await m.openConfirm() } }
            .kitButton(.destructive, tokens, busy: m.opening || m.freeChecking)
            .disabled(m.freePlan.value?.files.isEmpty ?? true)
        if !m.freeError.isEmpty {
            AlertLine(
                tokens: tokens, text: m.freeError, busy: m.opening,
                action: KitAction("Try again") { Task { await m.openConfirm() } })
        }
        Text("Nothing here formats the card; only the files in a verified plan are deleted.").muted(tokens)
    }

    @ViewBuilder private func summary(_ p: CardFreePlan) -> some View {
        if p.files.isEmpty {
            HStack(spacing: Scale.Space.m) {
                NoticeLine(.info, "No file on the card is backed up and checked yet.", tokens)
                Button { policy.byPointer(.standard) { m.step = .backup } } label: { Text("Back up first") }
                    .kitButton(.secondary, tokens)
            }
        } else {
            Text(verbatim: "\(CardModel.plural(p.files.count, "file")) (\(CardModel.bytes(p.bytes))) \(p.files.count == 1 ? "is" : "are") backed up and checked on: \(p.remotes.joined(separator: ", ")).")
        }
        if !p.skipped.isEmpty {
            HStack(spacing: Scale.Space.s) {
                Text(verbatim: "\(CardModel.plural(p.skipped.count, "file")) \(p.skipped.count == 1 ? "is" : "are") not, and \(p.skipped.count == 1 ? "stays" : "stay") on the card.")
                Button(m.why ? "Hide why" : "Show why") { policy.byPointer(m.why ? .exit : .standard) { m.why.toggle() } }
                    .kitButton(.link, tokens)
            }
            if m.why {
                FileList(tokens: tokens, lines: p.skipped.map { "\($0.cardPath): \($0.why)" })
                    .entering(policy, animated: startedByPointer)
            }
        }
    }

    /// The confirmation: shows the plan just fetched; focus starts on Cancel and Return is Cancel's, never Delete's.
    private func confirmSheet(_ p: CardFreePlan) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Delete \(CardModel.plural(p.files.count, "file")) (\(CardModel.bytes(p.bytes))) from the card?", tokens)
            Text(verbatim: "They are verified on: \(p.remotes.joined(separator: ", ")). This cannot be undone on the card.")
            if !p.onlyCopy.isEmpty {
                NoticeLine(
                    .warning,
                    "\(p.onlyCopy.joined(separator: ", ")) will be the only copy. Consider also keeping a second copy.",
                    tokens)
            }
            FileList(tokens: tokens, lines: p.files.map(\.cardPath), maxHeight: 180)
                .accessibilityLabel(Text("Files to delete"))
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { m.confirm = nil }
                    .kitButton(.secondary, tokens)
                    .keyboardShortcut(.defaultAction)
                    .focused($cancelFocus)
                Button { Task { await m.free(p) } } label: {
                    Text(verbatim: "Delete \(CardModel.plural(p.files.count, "file")) from the card")
                }
                .kitButton(.destructive, tokens)
            }
        }
        .padding(Scale.Space.xl)
        .frame(width: 520)
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .background(tokens(.bg))
        .onAppear { cancelFocus = true }
    }
}
