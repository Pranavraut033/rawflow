// SPDX-License-Identifier: GPL-3.0-or-later
// The Card view (S10 §2.7.8), the layout of the Tauri `views/Card.tsx` and `views/card/`: a stepper over the four
// steps, Import → Cull → Back up → Free card, and the step's pane under it. The state is `CardModel`
// (`AppModel+Card.swift`). Text from data uses `Text(verbatim:)`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.BackupReport
import struct RawflowProtocol.CardFreePlan
import struct RawflowProtocol.CardImportTripsReq
import struct RawflowProtocol.CullReport
import enum RawflowProtocol.Flag
import struct RawflowProtocol.FreeResult
import enum RawflowProtocol.RowTag
import struct RawflowProtocol.TripsImportResult
import SwiftUI

struct CardView: View {
    @Bindable var app: AppModel
    let tokens: Tokens

    var body: some View {
        @Bindable var m = app.card
        VStack(spacing: 0) {
            header(m)
            Divider().overlay(Rectangle().fill(tokens(.line)))
            if m.restored, let src = m.src {
                HStack(spacing: 12) {
                    Text(verbatim: "Continuing the card from \(src): \(m.shoots.joined(separator: ", ")).")
                        .muted(tokens).lineLimit(1).truncationMode(.middle)
                    plain("Start a new card") { m.startNew() }
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
            }
            ScrollView {
                pane(m)
                    .frame(maxWidth: 760, alignment: .leading)
                    .padding(24)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(tokens(.bg))
        .foregroundStyle(tokens(.text))
        .task { await m.loadRun() }
    }

    // MARK: Header and stepper

    private func header(_ m: CardModel) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Text("Card").font(.headline)
                Text(verbatim: m.tripsLine).foregroundStyle(tokens(.muted)).lineLimit(1).truncationMode(.tail)
                Spacer()
                if let next = m.next {
                    Button { m.step = next } label: { Text(verbatim: "Next: \(next.label) →") }
                        .buttonStyle(.borderedProminent)
                        .tint(tokens(.accent))
                }
            }
            HStack(spacing: 8) {
                ForEach(CardStep.allCases, id: \.self) { s in
                    stepButton(m, s)
                    if s != .free { Rectangle().fill(tokens(.line)).frame(width: 32, height: 1) }
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text("Card steps"))
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(tokens(.surface))
    }

    /// The current step is filled with the accent, a finished one carries a check, the next one says so.
    private func stepButton(_ m: CardModel, _ s: CardStep) -> some View {
        let current = m.step == s
        let done = m.finished.contains(s)
        return Button { m.step = s } label: {
            HStack(spacing: 6) {
                ZStack {
                    Circle().fill(current ? tokens(.accent) : done ? tokens(.success) : Color.clear)
                    Circle().stroke(current ? tokens(.accent) : done ? tokens(.success) : tokens(.line), lineWidth: 1)
                    if done {
                        Image(systemName: "checkmark").font(.system(size: 10, weight: .bold)).foregroundStyle(tokens(.onAccent))
                    } else {
                        Text(verbatim: "\(s.rawValue + 1)").font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(current ? tokens(.onAccent) : tokens(.muted))
                    }
                }
                .frame(width: 20, height: 20)
                Text(verbatim: s.label).fontWeight(current ? .semibold : .regular)
                if s == m.next { Text("next").font(.caption).foregroundStyle(tokens(.accent)) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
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

private extension View {
    func boxed(_ tokens: Tokens) -> some View {
        padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 8).stroke(tokens(.line)))
    }

    func muted(_ tokens: Tokens) -> some View { foregroundStyle(tokens(.muted)) }
}

/// "Copying… 84 of 212" with a slim bar and Cancel; before the first progress event only the label.
private struct RunningLine: View {
    let app: AppModel
    let tokens: Tokens
    let label: String
    let job: Int?
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            if let job, let p = app.jobs[job] {
                Text(verbatim: "\(label) \(p.done) of \(p.total)")
                ProgressView(value: Double(p.done), total: Double(max(p.total, 1)))
                    .tint(tokens(.info))
                    .frame(width: 140)
            } else {
                Text(verbatim: label)
                ProgressView().controlSize(.small)
            }
            Button("Cancel", action: cancel)
        }
    }
}

/// The step's error line: a warning sign and the core's own words.
private struct AlertLine: View {
    let tokens: Tokens
    let text: String

    var body: some View {
        if !text.isEmpty {
            Label { Text(verbatim: text) } icon: { Image(systemName: "exclamationmark.triangle") }
                .foregroundStyle(tokens(.danger))
        }
    }
}

@MainActor private func primary(_ title: String, tokens: Tokens, action: @escaping () -> Void) -> some View {
    Button(action: action) { Text(verbatim: title) }.buttonStyle(.borderedProminent).tint(tokens(.accent))
}

@MainActor private func plain(_ title: String, action: @escaping () -> Void) -> some View {
    Button(action: action) { Text(verbatim: title) }.buttonStyle(.bordered)
}

// MARK: - 1 Import (Tauri `card/Import.tsx`, `card/Trips.tsx`)

private struct ImportPane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            switch m.importRun {
            case .idle: plan
            case .running(let job):
                RunningLine(app: app, tokens: tokens, label: "Copying from \(m.sent?.src ?? m.src ?? "")…", job: job) {
                    m.cancel(job)
                }
                Text("Cancel keeps what is copied; importing again copies only the rest.").muted(tokens)
            case .done(let res): result(res)
            case .failed(let text):
                AlertLine(tokens: tokens, text: text)
                HStack {
                    if let sent = m.sent { primary("Try again", tokens: tokens) { Task { await m.copy(sent) } } }
                    if m.importPlan.value != nil { plain("Back to the trips") { m.backToTrips() } }
                    plain("Choose another folder…") { m.chooseCard() }
                }
            }
        }
    }

    @ViewBuilder private var plan: some View {
        switch m.importPlan {
        case .none:
            Text("Insert the card, then choose its folder (usually the card itself, with a DCIM folder inside).")
                .boxed(tokens)
            primary("Choose card folder…", tokens: tokens) { m.chooseCard() }
            Text("rawflow splits the card into trips by date. You name them, then the photos are copied into one folder per trip, checked by hash, and appear in Library. The card is not changed.")
                .muted(tokens)
        case .checking:
            HStack { ProgressView().controlSize(.small); Text("Reading the card…") }
        case .failed(let text):
            AlertLine(tokens: tokens, text: text)
            HStack {
                if let src = m.src { primary("Try again", tokens: tokens) { Task { await m.read(src) } } }
                plain("Choose another folder…") { m.chooseCard() }
            }
        case .ready(let already):
            if m.rows.isEmpty {
                Text(verbatim:
                    already > 0
                        ? "Everything on this card is already imported (\(CardModel.plural(already, "file")))."
                        : "No photos or videos were found in \(m.src ?? "")."
                )
                plain("Choose another folder…") { m.chooseCard() }
            } else {
                ready(already)
            }
        }
    }

    @ViewBuilder private func ready(_ already: Int) -> some View {
        let problem = m.problem
        HStack(spacing: 4) {
            Text(verbatim: "This card holds \(CardModel.plural(m.rows.count, "trip"))").font(.headline)
            if already > 0 {
                Text(verbatim: "· \(CardModel.plural(already, "file")) already imported").muted(tokens)
            }
        }
        VStack(spacing: 0) {
            ForEach($m.rows) { $r in
                if r.id != m.rows.first?.id { Divider().overlay(Rectangle().fill(tokens(.line))) }
                row($r)
            }
        }
        .background(RoundedRectangle(cornerRadius: 8).stroke(tokens(.line)))
        .onChange(of: m.rows) { Task { await m.refreshRows() } }
        HStack {
            Text(verbatim: "Into: \(m.root)").lineLimit(1).truncationMode(.middle).help(m.root)
            plain("Change…") { m.changeRoot() }
        }
        HStack(spacing: 12) {
            let n = m.rows.filter(\.include).count
            primary("Import \(CardModel.plural(n, "trip"))", tokens: tokens) {
                Task { await m.importSelected() }
            }
            .disabled(problem != nil)
            if let problem, !problem.alert { Text(verbatim: problem.text).muted(tokens) }
            plain("Choose another folder…") { m.chooseCard() }
        }
        if let problem, problem.alert { AlertLine(tokens: tokens, text: problem.text) }
        if let text = m.rowsError { AlertLine(tokens: tokens, text: text) }
    }

    private static func words(_ t: RowTag) -> String {
        switch t {
        case .alreadyImported: "already imported"
        case .addsToExisting: "adds to existing trip"
        case .newTrip: "new trip"
        }
    }

    private func row(_ b: Binding<EditableTrip>) -> some View {
        let r = b.wrappedValue
        let i = m.rows.firstIndex { $0.id == r.id } ?? 0
        return HStack(spacing: 8) {
            Toggle("Import this trip", isOn: b.include)
                .labelsHidden()
                .accessibilityLabel(Text(verbatim: "Import the trip of \(r.when)"))
            TextField("Trip name", text: b.name)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel(Text(verbatim: "Name of the trip of \(r.when)"))
            Text(verbatim: r.when).font(.caption).muted(tokens)
            Text(verbatim: i < m.tags.count ? Self.words(m.tags[i]) : "").font(.caption).muted(tokens)
                .padding(.horizontal, 8)
                .background(Capsule().stroke(tokens(.line)))
            Text(verbatim: CardModel.plural(r.photos, "photo") + (r.videos > 0 ? ", \(CardModel.plural(r.videos, "video"))" : ""))
                .monospacedDigit()
            Button { Task { await m.mergeNext(i) } } label: { Text("Merge with next") }
                .disabled(i == m.rows.count - 1)
                .accessibilityLabel(Text(verbatim: "Merge with next (\(r.when))"))
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
    }

    @ViewBuilder private func result(_ res: TripsImportResult) -> some View {
        let rep = res.report
        let nothingNew = !rep.cancelled && res.trips.allSatisfy { $0.folder == nil }
        Text(verbatim:
            rep.cancelled
                ? "Stopped; importing again copies only the rest."
                : nothingNew ? "Nothing new to import from this card." : "✓ Imported \(CardModel.plural(rep.trips.count, "trip"))."
        )
        if let a = res.auto {
            Text(verbatim: "Auto look: \(CardModel.plural(a.decided, "photo"))" + (a.failed > 0 ? ", \(a.failed) failed" : ""))
        }
        VStack(alignment: .leading, spacing: 6) {
            ForEach(rep.trips, id: \.name) { t in
                let r = t.report
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(t.name): " + (t.complete
                        ? "✓ Imported \(CardModel.plural(r.imported, "photo")) (\(CardModel.bytes(r.bytesCopied))), \(r.alreadyImported) already imported, \(r.jpegPairs) RAW + JPEG pairs."
                        : "stopped after \(CardModel.plural(r.imported, "photo")); importing again copies the rest.")
                        + (r.videos > 0 ? " Videos: \(r.videos) (counted; copied only when you back up with videos)." : ""))
                    if !r.conflicts.isEmpty {
                        AlertLine(
                            tokens: tokens,
                            text: "\(CardModel.plural(r.conflicts.count, "file")) \(r.conflicts.count == 1 ? "has" : "have") the same name as an imported photo but different content and \(r.conflicts.count == 1 ? "was" : "were") not imported: \(r.conflicts.joined(separator: ", "))"
                        )
                    }
                }
            }
        }
        HStack {
            if !rep.cancelled && !nothingNew { primary("Next: Cull →", tokens: tokens) { m.step = .cull } }
            if nothingNew { plain("Choose another folder…") { m.chooseCard() } }
            if rep.cancelled, let sent = m.sent {
                primary("Import again", tokens: tokens) { Task { await m.copy(sent) } }
            }
            ForEach(res.trips, id: \.name) { t in
                if let folder = t.folder { plain("Open \(t.name) in Library") { m.openInLibrary(folder) } }
            }
        }
    }
}

// MARK: - 2 Cull (Tauri `card/Cull.tsx`)

private struct CullPane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Button { Task { await m.suggest() } } label: { Text("Suggest rejects") }
                    .buttonStyle(.borderedProminent)
                    .tint(tokens(.accent))
                    .disabled(m.cullRun.running)
                Text("Finds soft, blurry and eyes-closed shots, and the best of each burst.")
            }
            if case .running(let job) = m.cullRun {
                RunningLine(app: app, tokens: tokens, label: "Looking at photos…", job: job) { m.cancel(job) }
            }
            if let rep = m.report { report(rep) }
            if m.reviewing { review }
            if let c = m.confirmed {
                Text(verbatim: "✓ \(CardModel.plural(c.n, "photo")) marked Rejected. Rejects only hide photos.")
                if !c.bad.isEmpty {
                    AlertLine(
                        tokens: tokens,
                        text: "\(CardModel.plural(c.bad.count, "photo")) could not be marked: \(c.bad.joined(separator: "; "))")
                }
                primary("Next: Back up →", tokens: tokens) { m.step = .backup }
            }
            if let text = m.cullRun.error {
                AlertLine(tokens: tokens, text: text)
                primary("Try again", tokens: tokens) { Task { await m.suggest() } }
            }
        }
        .sheet(isPresented: Binding(get: { m.details != nil }, set: { if !$0 { m.details = nil } })) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Photos that could not be looked at").font(.headline)
                ScrollView {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array((m.details ?? []).enumerated()), id: \.offset) { _, l in Text(verbatim: l) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 240)
                HStack {
                    Spacer()
                    Button("Close") { m.details = nil }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 480)
        }
    }

    @ViewBuilder private func report(_ rep: CullReport) -> some View {
        if rep.cancelled { Text("Stopped; the photos looked at so far are shown.") }
        if !rep.failed.isEmpty {
            HStack(spacing: 12) {
                AlertLine(
                    tokens: tokens, text: "\(CardModel.plural(rep.failed.count, "photo")) could not be looked at. The rest were.")
                Button("show details") { m.details = rep.failed.map(CardModel.rowText) }.buttonStyle(.link)
                plain("Try again") { Task { await m.suggest() } }
            }
        }
        if m.list.isEmpty && rep.failed.isEmpty {
            Text("✓ No photo looks soft or blurry. Every photo is kept.")
            primary("Next: Back up →", tokens: tokens) { m.step = .backup }
        }
    }

    @ViewBuilder private var review: some View {
        Text(verbatim: "\(CardModel.plural(m.list.count, "suggested reject")) — untick any you want to keep, then Confirm. Nothing is deleted.")
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 160), spacing: 8)], spacing: 8) {
            ForEach(m.list) { s in tile(s) }
        }
        Text("Click a photo to untick or tick it · P keep · X reject · U clear").muted(tokens)
        if let note = m.note { AlertLine(tokens: tokens, text: note.alert ? note.text : "") }
        if let note = m.note, !note.alert { Text(verbatim: note.text) }
        Button { Task { await m.confirmRejects() } } label: {
            Text(verbatim: "Confirm \(CardModel.plural(m.ticked.count, "reject"))")
        }
        .buttonStyle(.borderedProminent)
        .tint(tokens(.accent))
        .disabled(m.busy || m.ticked.isEmpty)
    }

    /// One suggestion: its thumbnail (a neutral box until there is one), the file name and the state as text.
    private func tile(_ s: Suggested) -> some View {
        let on = !m.unticked.contains(s.hash)
        return Button { m.toggle(s.hash) } label: {
            VStack(alignment: .leading, spacing: 4) {
                ZStack {
                    Rectangle().fill(tokens(.photoSurround))
                    if let image = m.thumbs[s.hash] { Image(nsImage: image).resizable().scaledToFit() }
                }
                .aspectRatio(3 / 2, contentMode: .fit)
                .clipped()
                HStack {
                    Text(verbatim: s.name).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
                    Spacer()
                    Image(systemName: on ? "checkmark.square" : "square")
                }
                .padding(.horizontal, 8)
                Text(verbatim: "✦ Suggested reject: \(s.reason)").font(.caption).muted(tokens)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 8)
            }
            .background(tokens(.surface))
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(on ? tokens(.accent) : tokens(.line), lineWidth: on ? 2 : 1))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: "\(s.name): \(s.reason)"))
        .accessibilityValue(Text(verbatim: on ? "ticked" : "unticked"))
        .task { await m.thumb(s.hash) }
        .onKeyPress { press in
            switch press.characters {
            case "p": Task { await m.flag(s, .pick) }
            case "x": Task { await m.flag(s, .reject) }
            case "u": Task { await m.flag(s, .none) }
            default: return .ignored
            }
            return .handled
        }
        .contextMenu {
            Button("Keep (P)") { Task { await m.flag(s, .pick) } }
            Button("Reject (X)") { Task { await m.flag(s, .reject) } }
            Button("Clear flag (U)") { Task { await m.flag(s, .none) } }
        }
    }
}

// MARK: - 3 Back up (Tauri `card/Backup.tsx`)

private struct BackupPane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if case .running(let job) = m.backupRun {
                RunningLine(app: app, tokens: tokens, label: "Copying and checking…", job: job) { m.cancel(job) }
                Text("You can go to Edit; the backup keeps running and shows in the top bar. Cancel keeps what is checked; starting again does only the rest.")
                    .muted(tokens)
            }
            if let rep = m.backupRun.value { result(rep) }
            if let text = m.backupRun.error {
                AlertLine(tokens: tokens, text: text)
                HStack {
                    primary("Try again", tokens: tokens) { Task { await m.backup() } }
                    plain("Choose another destination") { m.backupRun = .idle }
                }
            }
            if !m.backupRun.running { choices }
        }
        .task(id: m.backupKey) { await m.readBackupPlan() }
    }

    @ViewBuilder private func result(_ rep: BackupReport) -> some View {
        Text(verbatim:
            (rep.cancelled ? "Stopped; starting again does only the rest. " : "")
                + "✓ \(CardModel.plural(rep.verified, "photo")) copied and checked."
                + (rep.failed.isEmpty ? "" : " ⚠ \(rep.failed.count) failed:"))
        if !rep.failed.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Array(rep.failed.enumerated()), id: \.offset) { _, f in Text(verbatim: CardModel.rowText(f)) }
            }
            primary("Retry failed", tokens: tokens) { Task { await m.backup() } }
        }
        if rep.failed.isEmpty && !rep.cancelled {
            ForEach(m.importedTrips, id: \.folder) { t in
                if let id = t.folder { plain("Export \(t.name) →") { m.exportTrip(id) } }
            }
            primary("Next: Free card →", tokens: tokens) { m.step = .free }
        }
    }

    @ViewBuilder private var choices: some View {
        let ready = m.backupPlan.value
        let n = ready?.selected ?? 0
        VStack(alignment: .leading, spacing: 8) {
            Text("Destination").font(.caption).fontWeight(.semibold).muted(tokens)
            HStack(spacing: 8) {
                radio(.local, "Folder on a drive")
                plain("Choose…") { m.chooseBackupFolder() }
                Text(verbatim: m.folder ?? "No folder chosen").muted(tokens).lineLimit(1).truncationMode(.middle)
            }
            HStack(spacing: 8) {
                radio(.remote, "rclone remote")
                TextField("name:", text: $m.remote)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 200)
                    .accessibilityLabel(Text("rclone remote name"))
                    .onChange(of: m.remote) { m.dest = .remote }
            }
        }
        VStack(alignment: .leading, spacing: 6) {
            Text("Include").font(.caption).fontWeight(.semibold).muted(tokens)
            HStack(spacing: 16) {
                Toggle("Rejects (into \"rejects/\")", isOn: $m.rejects)
                Toggle("Videos (into \"videos/\")", isOn: $m.videos)
            }
        }
        switch m.backupPlan {
        case .checking: Text("Checking…")
        case .failed(let text): AlertLine(tokens: tokens, text: text)
        case .ready(let p):
            Text(verbatim: "Plan: \(CardModel.plural(p.selected, "photo")), \(CardModel.bytes(p.bytes)) to \(p.dest). \(CardModel.plural(p.rejectsLeftOut, "reject")) and \(CardModel.plural(p.videosLeftOut, "video")) left out. \(p.alreadyVerified) already backed up and checked.")
                .boxed(tokens)
        case .none: EmptyView()
        }
        Button { Task { await m.backup() } } label: { Text(verbatim: "Back up \(CardModel.plural(n, "photo"))") }
            .buttonStyle(.borderedProminent)
            .tint(tokens(.accent))
            .disabled(n == 0)
        Text("Signing in to Google Drive or OneDrive and a list of remotes come with Sync (Phase 6); here a remote is one you set up with rclone.")
            .muted(tokens)
    }

    private func radio(_ d: CardModel.Dest, _ title: String) -> some View {
        Button { m.dest = d } label: {
            Label { Text(verbatim: title) } icon: { Image(systemName: m.dest == d ? "largecircle.fill.circle" : "circle") }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(m.dest == d ? .isSelected : [])
    }
}

// MARK: - 4 Free the card (Tauri `card/Free.tsx`)

private struct FreePane: View {
    @Bindable var m: CardModel
    let app: AppModel
    let tokens: Tokens
    @FocusState private var cancelFocus: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if case .running(let job) = m.freeRun {
                RunningLine(app: app, tokens: tokens, label: "Deleting…", job: job) { m.cancel(job) }
            }
            if let res = m.freeRun.value { result(res) }
            if let text = m.freeRun.error {
                AlertLine(tokens: tokens, text: text)
                primary("Make a new plan", tokens: tokens) { m.newFreePlan() }
            }
            if m.freeRun.idle { planView }
        }
        .task(id: m.freeKey) { await m.readFreePlan() }
        .sheet(isPresented: Binding(get: { m.confirm != nil }, set: { if !$0 { m.confirm = nil } })) {
            if let p = m.confirm { confirmSheet(p) }
        }
    }

    @ViewBuilder private func result(_ res: FreeResult) -> some View {
        if !res.refused.isEmpty {
            AlertLine(tokens: tokens, text: "Something changed since the plan; nothing was deleted.")
            VStack(alignment: .leading, spacing: 2) {
                ForEach(res.refused, id: \.cardPath) { r in Text(verbatim: "\(r.cardPath): \(r.why)") }
            }
            primary("Make a new plan", tokens: tokens) { m.newFreePlan() }
        } else {
            Text(verbatim:
                (res.cancelled ? "Stopped. " : "")
                    + "✓ Freed \(CardModel.bytes(res.bytes)): \(CardModel.plural(res.deleted.count, "file")) deleted.")
            if !res.errors.isEmpty {
                AlertLine(
                    tokens: tokens,
                    text: "\(res.errors.count) could not be deleted: \(res.errors.map { "\($0.cardPath) (\($0.why))" }.joined(separator: ", "))"
                )
            }
            primary("Done", tokens: tokens) { m.newFreePlan() }
        }
    }

    @ViewBuilder private var planView: some View {
        let ready = m.freePlan.value
        switch m.freePlan {
        case .checking: Text("Checking…")
        case .failed(let text): AlertLine(tokens: tokens, text: text)
        case .ready(let p): summary(p)
        case .none: EmptyView()
        }
        Toggle("Also delete rejects that have no backup", isOn: $m.freeRejects)
        HStack(spacing: 12) {
            Button { Task { await m.openConfirm() } } label: { Text("Free card…") }
                .buttonStyle(.bordered)
                .foregroundStyle(tokens(.danger))
                .disabled(ready == nil || ready?.files.isEmpty == true)
            if let ready, ready.files.isEmpty {
                Text("Nothing is backed up and checked yet: back up first.").muted(tokens)
            }
        }
        AlertLine(tokens: tokens, text: m.freeError)
        Text("Nothing here formats the card; only the files in a verified plan are deleted.").muted(tokens)
    }

    private func summary(_ p: CardFreePlan) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(verbatim:
                p.files.isEmpty
                    ? "No file on the card is backed up and checked yet."
                    : "\(CardModel.plural(p.files.count, "file")) (\(CardModel.bytes(p.bytes))) \(p.files.count == 1 ? "is" : "are") backed up and checked on: \(p.remotes.joined(separator: ", "))."
            )
            if !p.skipped.isEmpty {
                HStack(spacing: 4) {
                    Text(verbatim: "\(CardModel.plural(p.skipped.count, "file")) \(p.skipped.count == 1 ? "is" : "are") not and stay on the card (")
                    Button(m.why ? "hide why" : "show why") { m.why.toggle() }.buttonStyle(.link)
                    Text(")")
                }
                if m.why {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(p.skipped, id: \.cardPath) { s in Text(verbatim: "\(s.cardPath): \(s.why)") }
                    }
                }
            }
        }
        .boxed(tokens)
    }

    /// The confirmation: shows the plan just fetched; focus starts on Cancel and Return is Cancel's, never Delete's.
    private func confirmSheet(_ p: CardFreePlan) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(verbatim: "Delete \(CardModel.plural(p.files.count, "file")) (\(CardModel.bytes(p.bytes))) from the card?")
                .font(.headline)
            Text(verbatim: "They are verified on: \(p.remotes.joined(separator: ", ")). This cannot be undone on the card.")
            if !p.onlyCopy.isEmpty {
                AlertLine(
                    tokens: tokens,
                    text: "\(p.onlyCopy.joined(separator: ", ")) will be the only copy. Consider also keeping a second copy.")
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(p.files, id: \.cardPath) { f in
                        Text(verbatim: f.cardPath).padding(.vertical, 2).frame(maxWidth: .infinity, alignment: .leading)
                        Divider().overlay(Rectangle().fill(tokens(.line)))
                    }
                }
            }
            .frame(height: 180)
            .accessibilityLabel(Text("Files to delete"))
            HStack {
                Button("Cancel") { m.confirm = nil }
                    .keyboardShortcut(.defaultAction)
                    .focused($cancelFocus)
                Spacer()
                Button { Task { await m.free(p) } } label: {
                    Text(verbatim: "Delete \(CardModel.plural(p.files.count, "file")) from the card")
                }
                .foregroundStyle(tokens(.danger))
            }
        }
        .padding(20)
        .frame(width: 520)
        .onAppear { cancelFocus = true }
    }
}
