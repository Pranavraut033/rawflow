// SPDX-License-Identifier: GPL-3.0-or-later
// The Card view (S10 §2.7.8): the chosen trip's step bar and, under it, Import, Cull or Free card. The bar leads to the
// steps that have their own view (Edit, Export, Back up). The state is `CardModel`
// (`AppModel+Card.swift`). Looks, motion and loaders come from the kit (`design/BRAND.md`). Text from data uses
// `Text(verbatim:)`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.CardFreePlan
import struct RawflowProtocol.CullReport
import enum RawflowProtocol.Flag
import struct RawflowProtocol.FreeResult
import enum RawflowProtocol.RowTag
import struct RawflowProtocol.TripFolder
import enum RawflowProtocol.TripStep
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
                        .frame(maxWidth: step(m) == .free ? 760 : .infinity, alignment: .leading)
                        .padding(Scale.Space.xl)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .id(step(m))
                .transition(startedByPointer ? policy.fadeIn : .identity)
                if step(m) == .import, ImportBar.shows(m) { ImportBar(m: m, tokens: tokens) }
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

    // MARK: Header

    private func header(_ m: CardModel) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: Scale.Space.m) {
                PageTitle(step(m) == .import ? "Import" : "Card", tokens)
                tripMenu(m)
                Spacer()
                if m.restored, let src = m.src {
                    let text = "Continuing the card from \(src)"
                    NoticeLine(.info, text, tokens).lineLimit(1).truncationMode(.middle).help(Text(verbatim: text))
                    Button("Start a new card") { policy.easeIfClicked(.standard) { m.startNew() } }.kitButton(.secondary, tokens)
                }
            }
            .padding(.horizontal, Scale.Space.l)
            .frame(height: 44)
            if let trip = m.tripRef {
                Divider().overlay(Rectangle().fill(tokens(.line)))
                TripBar(app: app, trip: trip, buttons: leadsOn(m), tokens: tokens)
            }
        }
        .background(tokens(.surface))
        .allowsHitTesting(!m.restoring)
    }

    /// Any trip, not only this card's.
    @ViewBuilder private func tripMenu(_ m: CardModel) -> some View {
        if !app.trips.isEmpty {
            Menu {
                ForEach(app.trips) { t in
                    Button {
                        guard m.choose(TripFolder(folder: t.folder, name: t.name)) else { return }
                        m.restored = false
                        // Import has nothing to show for a trip that is in already, unless it was just copied.
                        if m.step == .import, m.importRun.idle { m.step = .cull }
                    } label: {
                        Text(verbatim: t.name)
                    }
                }
            } label: {
                HStack(spacing: Scale.Space.xs) {
                    Text(verbatim: m.shoots.first ?? "Choose a trip").lineLimit(1).truncationMode(.middle)
                    Image(systemName: "chevron.up.chevron.down").accessibilityHidden(true)
                }
            }
            .menuStyle(.button).menuIndicator(.hidden).kitButton(.secondary, tokens).fixedSize()
            .help("The trip these steps are for")
        }
    }

    /// The open step; clearing the card only where it is shown, or while its result is to be read.
    private func step(_ m: CardModel) -> CardStep {
        m.step == .free && !app.backingUpShown && m.freeRun.idle ? .cull : m.step
    }

    /// The bar has the main button once the pane has none: not while a card is being read or copied, nor for the step
    /// that is open.
    private func leadsOn(_ m: CardModel) -> Bool {
        let next = m.tripRef.flatMap(app.flow.status)?.next
        switch step(m) {
        case .import: return m.importRun.value.map { r in !r.report.cancelled && r.trips.contains { $0.folder != nil } } ?? false
        case .cull: return next != .cull && !m.reviewing
        case .free: return next != .freeCard
        }
    }

    @ViewBuilder private func pane(_ m: CardModel) -> some View {
        switch step(m) {
        case .import: ImportPane(m: m, app: app, tokens: tokens)
        case .cull: CullPane(m: m, app: app, tokens: tokens)
        case .free: FreePane(m: m, app: app, tokens: tokens)
        }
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
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            // How the copying goes, and how it ended, stand above the film; the trips to name stand below it.
            if !m.importRun.idle { words.frame(maxWidth: .infinity) }
            // Outside the words' cases, so it stays as it is when the copying ends.
            if shows, let film = m.film {
                Group {
                    if !film.reel.frames.isEmpty {
                        ImportScene(film: film, style: app.importStyle, running: m.importRun.running, tokens: tokens)
                    } else if let why = film.failed {
                        AlertLine(
                            tokens: tokens, kind: .warning, text: "The photos cannot be shown here. \(why)",
                            action: KitAction("Try again") { Task { await film.read() } })
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .loading(film.reading, label: "Reading the card's photos…") { ImportSkeleton(tokens: tokens) }
                .id(ObjectIdentifier(film))
            }
            Group {
                if m.importRun.idle { words }
                if let res = m.importRun.value {
                    ImportedTrips(m: m, res: res, backingUp: app.backingUpShown, tokens: tokens).frame(maxWidth: 760, alignment: .leading)
                }
            }
            .frame(maxWidth: .infinity)
        }
        .motion(.standard, value: m.importRun.phase)
        .notes(m.importRun.running, $ran)
    }

    /// The film is there from the plan on: the same one is then filled by the import.
    private var shows: Bool { !m.importRun.idle || m.importPlan.value != nil && !m.rows.isEmpty && m.copies }

    private var words: some View {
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
                .transition(startedByPointer ? policy.fadeIn : .identity)
            case .done(let res):
                ImportResult(m: m, res: res, draws: ran, tokens: tokens).transition(policy.fadeIn)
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
                .transition(policy.fadeIn)
            }
        }
        // As high as the progress, so the film stays where it is when the result takes its place.
        .frame(maxWidth: 760, minHeight: m.importRun.idle ? nil : 104, alignment: .topLeading)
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
            Text("rawflow splits the card into trips by date. You name them, then the photos are copied into one folder per trip, checked by hash, and appear in Library. Or open them straight from the card, without a copy. The card is not changed.")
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
                    message: (already > 0
                        ? "\(m.leftOut.isEmpty ? "Everything on it" : "Every photo and video rawflow can read") is already imported (\(CardModel.plural(already, "file")))."
                        : "No photos or videos rawflow can read were found in \(m.src ?? "").")
                        + (CardModel.leftOutText(m.leftOut).map { " \($0)" } ?? ""),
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
        Toggle("Copy the photos to a folder", isOn: $m.copies).disabled(m.importing)
        if m.copies { copyPlan } else { openInPlace }
    }

    @ViewBuilder private var openInPlace: some View {
        Text("Edit straight from the card. Your edits are kept on this Mac, and the card is not changed.")
            .muted(tokens)
        AlertLine(
            tokens: tokens, kind: .warning,
            text: "The card stays the only place these photos are. Keep it in while you edit, and don't erase it before you have copied them.")
        HStack(spacing: Scale.Space.s) {
            Button("Open from the card") { m.openFromCard() }.kitButton(.primary, tokens)
            chooseAnother
        }
    }

    @ViewBuilder private var copyPlan: some View {
        if let text = CardModel.leftOutText(m.leftOut) { AlertLine(tokens: tokens, kind: .warning, text: text) }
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
        if let text = m.rowsError {
            AlertLine(
                tokens: tokens, text: text, action: KitAction("Try again") { Task { await m.refreshRows() } })
        }
    }
}

/// Where the copies go and the button that starts, always in sight below the film and the trips.
private struct ImportBar: View {
    @Bindable var m: CardModel
    let tokens: Tokens

    static func shows(_ m: CardModel) -> Bool {
        m.importRun.idle && m.importPlan.value != nil && !m.rows.isEmpty && m.copies
    }

    var body: some View {
        VStack(spacing: 0) {
            Divider().overlay(Rectangle().fill(tokens(.line)))
            HStack(spacing: Scale.Space.s) {
                Text(verbatim: "Into: \(m.root)").lineLimit(1).truncationMode(.middle).help(m.root)
                Button("Change…") { m.changeRoot() }.kitButton(.secondary, tokens)
                Spacer(minLength: Scale.Space.m)
                if let problem = m.problem {
                    if problem.alert {
                        AlertLine(tokens: tokens, text: problem.text)
                    } else {
                        Text(verbatim: problem.text).muted(tokens)
                    }
                }
                Button("Choose another folder…") { m.chooseCard() }.kitButton(.secondary, tokens).disabled(m.importing)
                let n = m.rows.filter(\.include).count
                Button { Task { await m.importSelected() } } label: {
                    Text(verbatim: "Import \(CardModel.plural(n, "trip"))").monospacedDigit()
                }
                .kitButton(.primary, tokens, busy: m.importing)
                .disabled(m.problem != nil || m.merging != nil)
            }
            .padding(.horizontal, Scale.Space.xl)
            .padding(.vertical, Scale.Space.s)
        }
        .background(tokens(.surface))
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
            Skeleton(tokens: tokens).frame(width: 260, height: KitButton.height)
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
                KitField(
                    placeholder: "Trip name", text: $row.name, spoken: "Name of the trip of \(row.when)", tokens: tokens)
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
            if let a = res.auto, a.decided + a.failed > 0 {
                Text(verbatim: "Auto look: \(CardModel.plural(a.decided, "photo"))" + (a.failed > 0 ? ", \(a.failed) failed" : ""))
                    .muted(tokens)
            }
            if let text = CardModel.leftOutText(rep.leftOut) { AlertLine(tokens: tokens, kind: .warning, text: text) }
            let left = rep.trips.reduce(0) { $0 + $1.report.conflicts.count }
            if left > 0 {
                AlertLine(tokens: tokens, kind: .warning, text: "\(CardModel.plural(left, "file")) \(left == 1 ? "was" : "were") not imported. The names are below the photos.")
            }
            if rep.cancelled, let sent = m.sent {
                Button("Import again") { Task { await m.copy(sent) } }.kitButton(.primary, tokens)
            } else if nothingNew {
                Button("Choose another folder…") { m.chooseCard() }.kitButton(.primary, tokens)
            }
        }
    }
}

/// What came of each trip.
private struct ImportedTrips: View {
    let m: CardModel
    let res: TripsImportResult
    let backingUp: Bool
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            ForEach(res.report.trips, id: \.name) { trip($0) }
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
            .frame(minHeight: KitButton.height)
            if t.complete {
                PlanLine(tokens: tokens, name: "Imported", value: "\(CardModel.plural(r.imported, "photo")) (\(CardModel.bytes(r.bytesCopied)))")
                PlanLine(tokens: tokens, name: "Already imported", value: "\(r.alreadyImported)")
                PlanLine(tokens: tokens, name: "RAW + JPEG pairs", value: "\(r.jpegPairs)")
            } else {
                NoticeLine(.info, "Stopped after \(CardModel.plural(r.imported, "photo")); importing again copies the rest.", tokens)
            }
            if r.videos > 0 {
                PlanLine(tokens: tokens, name: "Videos", value: "\(r.videos) (counted, \(backingUp ? "copied only when you back up with videos" : "not copied"))")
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

    /// Culling is the trip's next step; else the bar has the main button.
    private var first: Bool { m.tripRef.flatMap(app.flow.status).map { $0.next == .cull } ?? true }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            HStack(spacing: Scale.Space.m) {
                Button("Suggest rejects") { Task { await m.suggest() } }
                    .kitButton(first && (m.cullRun.idle || m.cullRun.running) ? .primary : .secondary, tokens, busy: m.cullRun.running)
                    .disabled(m.busy)
                Text("Finds soft, blurry and eyes-closed shots, and the best of each burst.").muted(tokens)
            }
            if case .running(let job) = m.cullRun {
                RunningLine(app: app, tokens: tokens, label: "Looking at photos…", job: job) { m.cancel(job) }
                    .frame(maxWidth: 760)
                    .transition(startedByPointer ? policy.fadeIn : .identity)
            }
            if let rep = m.report { report(rep).transition(policy.fadeIn) }
            if m.reviewing { review.transition(policy.fadeIn) }
            if let c = m.confirmed { confirmed(c).transition(policy.fadeIn) }
            if let text = m.cullRun.error {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The photos could not be looked at", message: text,
                    action: KitAction("Try again") { Task { await m.suggest() } })
                .transition(policy.fadeIn)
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
        .sheetPage(tokens, width: 480)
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
        if rep.skipped > 0 {
            NoticeLine(
                .info, "\(CardModel.plural(rep.skipped, "photo")) not looked at: only RAW photos can be checked for sharpness.", tokens)
        }
        if m.list.isEmpty && rep.failed.isEmpty && rep.measured > 0 {
            SuccessLine(tokens: tokens, text: "No photo looks soft or blurry. Every photo is kept.", draws: ran)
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
        .frame(minHeight: KitButton.height, alignment: .leading)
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
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let on = !m.unticked.contains(s.hash)
        let shape = RoundedRectangle(cornerRadius: Scale.Radius.medium)
        Button { policy.easeIfClicked(.fast) { m.toggle(s.hash) } } label: {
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
        .tileRing(tokens, outset: 0)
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

// MARK: - 3 Free card (Tauri `card/Free.tsx`)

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
            case .idle: planView.transition(startedByPointer ? policy.fadeIn : .identity)
            case .running(let job):
                RunningLine(app: app, tokens: tokens, label: "Freeing the card…", job: job) { m.cancel(job) }
                    .transition(startedByPointer ? policy.fadeIn : .identity)
            case .done(let res): result(res).transition(policy.fadeIn)
            case .failed(let text):
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger,
                    title: "The card was not freed", message: text,
                    action: KitAction("Make a new plan") { m.newFreePlan() })
                .transition(policy.fadeIn)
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
            Button("Done") { m.newFreePlan() }.kitButton(.secondary, tokens)
        }
    }

    @ViewBuilder private var planView: some View {
        // Three lines hold the tallest summary: "Back up first" and, under it, "Show why".
        PlanBox(
            plan: m.freePlan, checking: m.freeChecking, label: "Checking what is backed up…", empty: "", lines: 3,
            tokens: tokens, retry: { m.freeAgain += 1 }, content: summary)
        Toggle("Also delete rejects that have no backup", isOn: $m.freeRejects).tint(tokens(.accent))
            .help("Rejects are left out of a backup unless you ask for them")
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
        if p.freed == true {
            NoticeLine(.success, "Already freed: this trip's photos are no longer on the card.", tokens)
        } else if p.files.isEmpty {
            HStack(spacing: Scale.Space.m) {
                NoticeLine(.info, "No file on the card is backed up and checked yet.", tokens)
                if let status = m.tripRef.flatMap(app.flow.status), status.next != .backUp {
                    Button("Back up first") { app.flow.open(.backUp, status) }.kitButton(.secondary, tokens)
                }
            }
        } else {
            let files = "\(CardModel.plural(p.files.count, "file")) (\(CardModel.bytes(p.bytes)))"
            // The plan does not say which of its files have no backup.
            Text(verbatim: m.freeRejects
                ? "\(files) can be deleted, including any rejects without a backup."
                : "\(files) \(p.files.count == 1 ? "is" : "are") backed up and checked on: \(p.remotes.joined(separator: ", ")).")
        }
        if !p.skipped.isEmpty {
            HStack(spacing: Scale.Space.s) {
                Text(verbatim: "\(CardModel.plural(p.skipped.count, "file")) \(p.skipped.count == 1 ? "is" : "are") not, and \(p.skipped.count == 1 ? "stays" : "stay") on the card.")
                Button(m.why ? "Hide why" : "Show why") { policy.easeIfClicked(m.why ? .exit : .standard) { m.why.toggle() } }
                    .kitButton(.link, tokens)
            }
            if m.why {
                FileList(tokens: tokens, lines: p.skipped.map { "\($0.cardPath): \($0.why)" })
                    .transition(startedByPointer ? policy.fadeIn : .identity)
            }
        }
    }

    /// The confirmation: shows the plan just fetched; focus starts on Cancel and Return is Cancel's, never Delete's.
    private func confirmSheet(_ p: CardFreePlan) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            PageTitle("Delete \(CardModel.plural(p.files.count, "file")) (\(CardModel.bytes(p.bytes))) from the card?", tokens)
            if m.freeRejects {
                NoticeLine(.warning, "Rejects that have no backup are deleted too. They cannot be got back.", tokens)
            }
            let places = p.remotes.joined(separator: ", ")
            let verified = places.isEmpty ? "" : "\(m.freeRejects ? "The others" : "They") are verified on: \(places). "
            Text(verbatim: verified + "This cannot be undone on the card.")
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
        .sheetPage(tokens, width: 520)
        .onAppear { cancelFocus = true }
    }
}
