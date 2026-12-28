// SPDX-License-Identifier: GPL-3.0-or-later
// Backing up one trip (S10 §2.7): what is copied and where it goes, the plan, the progress and what came of it with the
// next step. The state is `BackUpModel`. Text from data uses `Text(verbatim:)`.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.BackupPlan
import struct RawflowProtocol.BackupReport
import enum RawflowProtocol.CardDest
import struct RawflowProtocol.TripStatus
import struct RawflowProtocol.TripStatusReq
import SwiftUI

struct BackUpView: View {
    @Bindable var app: AppModel
    @Bindable var m: BackUpModel
    let tokens: Tokens
    @State private var ran = false
    /// The place whose cloud folder is being typed.
    @State private var typing: BackUpModel.Place?
    @State private var remote = ""
    /// The height of what stands over the pairs, and the least it keeps after a pair was held: that pair must not move away
    /// from under the pointer when the progress takes the place of the result.
    @State private var above: CGFloat = 0
    @State private var keep: CGFloat = 0
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(spacing: 0) {
            if let trip = m.trip {
                TripBar(app: app, trip: trip, buttons: false, tokens: tokens).background(tokens(.surface))
                Divider().overlay(Rectangle().fill(tokens(.line)))
                ScrollViewReader { scroller in
                    ScrollView {
                        VStack(alignment: .leading, spacing: Scale.Space.xl) {
                            if let status = m.status {
                                VStack(alignment: .leading, spacing: Scale.Space.l) {
                                    PageTitle("Back up \(status.name)", tokens)
                                    content(status)
                                }
                                .frame(maxWidth: 760, alignment: .leading)
                                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { above = $0 }
                                .frame(minHeight: keep, alignment: .top)
                                // Of an added folder only the exports can be backed up, so its photos have no twin.
                                if status.trip != nil {
                                    CopyPairs(app: app, m: m, inLibrary: status.folder != nil, tokens: tokens) {
                                        keep = above
                                        Task { await m.copyAgain() }
                                    } reveal: { scroller.scrollTo($0) }
                                    .id(m.trip)
                                }
                            }
                        }
                        .padding(Scale.Space.xl)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            } else {
                StateCard(
                    tokens: tokens, icon: "externaldrive", title: "No trip chosen",
                    message: "Choose a trip in Library, then back it up.",
                    action: KitAction("Go to Library") { app.go(.library) })
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .font(.scale(.body))
        .foregroundStyle(tokens(.text))
        .tint(tokens(.accent))
        .overlayPreferenceValue(SeenPhoto.self) { seen in LargePhoto(app: app, seen: seen, tokens: tokens) }
        .background(tokens(.bg))
        .motion(.standard, value: m.run.phase)
        .onChange(of: m.run.idle) { if m.run.idle { keep = 0 } }
        .notes(m.run.running, $ran)
        .task { await app.cloud.load() }
        .task(id: m.key) { await m.readPlan() }
        .task(id: m.copiesKey) { await m.readCopies() }
        .task(id: FlowModel.Ask(trip: TripStatusReq(folder: m.status?.folder, trip: nil), turn: app.flow.turn)) { await m.readPhotos() }
    }

    @ViewBuilder private func content(_ status: TripStatus) -> some View {
        switch m.run {
        case .idle:
            choices(status).transition(startedByPointer ? policy.fadeIn : .identity)
        case .running(let job):
            VStack(alignment: .leading, spacing: Scale.Space.m) {
                RunningLine(
                    app: app, tokens: tokens, label: "Backing up and checking…", unit: " files", job: job, cancel: m.cancel)
                Text("You can go on working: the backup keeps running and shows in the top bar. Cancel keeps what is copied.")
                    .muted(tokens)
            }
            .transition(startedByPointer ? policy.fadeIn : .identity)
        case .done(let report):
            result(report).transition(policy.fadeIn)
        case .failed(let why):
            AlertLine(tokens: tokens, text: why, action: retry("Try again"))
                .transition(policy.fadeIn)
            Button("Change the choices") { m.change() }.kitButton(.link, tokens)
        }
    }

    private func retry(_ label: String) -> KitAction { KitAction(label) { Task { await m.start() } } }

    // MARK: Choices

    @ViewBuilder private func choices(_ s: TripStatus) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            if s.trip != nil {
                row("RAW files", CardModel.plural(s.backup.raws.files, "file")) { place(.raws, s) }
                typed(.raws)
                row("Edits and versions", CardModel.plural(s.backup.edits.files, "photo")) {
                    Text("with the RAW files").muted(tokens)
                }
            }
            if s.backup.exports.files > 0 {
                row("Exports", CardModel.plural(s.backup.exports.files, "file"), on: s.trip == nil ? nil : $m.withExports) {
                    place(.exports, s).disabled(!m.withExports)
                }
                typed(.exports)
            } else {
                row("Exports", "none") { Text("Nothing exported yet").muted(tokens) }
            }
            if s.trip != nil, s.rejects > 0 || s.backup.videos.files > 0 {
                HStack(spacing: Scale.Space.l) {
                    Text("Also copy").muted(tokens)
                    if s.rejects > 0 { Toggle("Rejects (\(s.rejects))", isOn: $m.rejects) }
                    if s.backup.videos.files > 0 {
                        Toggle(
                            "Videos (\(s.backup.videos.files))",
                            isOn: Binding(get: { m.videos }, set: { m.videosChoice = $0 }))
                    }
                }
            }
        }
        if [m.dest(.raws), m.withExports ? m.dest(.exports) : nil].contains(where: Self.inICloud) {
            Text("iCloud Drive: macOS uploads the copies. rawflow checks the ones on this Mac.").muted(tokens)
        }
        PlanBox(
            plan: m.plan, checking: m.checking, label: "Checking what is already backed up…",
            empty: s.trip == nil && s.backup.exports.files == 0
                ? "Export photos first. The RAW files of this folder did not come from a card, so only its exports can be backed up."
                : m.destsLoaded ? "Choose where the copies go to see what will be copied." : "",
            lines: 4, tokens: tokens, retry: m.planAgain, content: summary)
        HStack(spacing: Scale.Space.s) {
            Button("Cancel") { app.back() }.kitButton(.secondary, tokens)
            Button("Back up and check") { Task { await m.start() } }
                .kitButton(.primary, tokens, busy: m.checking)
                .disabled(m.empty)
                .help("Copy the files, then compare every copy with its original")
        }
    }

    private func row<Content: View>(
        _ title: String, _ count: String, on: Binding<Bool>? = nil, @ViewBuilder _ to: () -> Content
    ) -> some View {
        HStack(spacing: Scale.Space.m) {
            Group {
                if let on { Toggle(isOn: on) { Text(verbatim: title) } } else { Text(verbatim: title) }
            }
            .frame(width: 160, alignment: .leading)
            Text(verbatim: count).monospacedDigit().muted(tokens).frame(width: 90, alignment: .leading)
            Image(systemName: "arrow.right").muted(tokens).accessibilityHidden(true)
            to()
            Spacer(minLength: 0)
        }
        .frame(minHeight: KitButton.height)
    }

    /// Where a part goes: the last place chosen, the places that hold this trip already, or another one.
    private func place(_ place: BackUpModel.Place, _ s: TripStatus) -> some View {
        let now = m.dest(place)
        let known = s.backup.rawDests.filter { $0 != now }
        return Menu {
            ForEach(known, id: \.self) { dest in
                Button { m.choose(dest, for: place) } label: { Text(verbatim: words(dest)) }
            }
            if !known.isEmpty { Divider() }
            Button("Choose a folder…") { m.chooseFolder(for: place) }
            let clouds = app.cloud.backups.filter { cloud in !known.contains(cloud.dest) }
            if !clouds.isEmpty { Divider() }
            ForEach(clouds, id: \.dest) { cloud in
                Button { m.choose(cloud.dest, for: place) } label: { Text(verbatim: cloud.words) }
            }
            Divider()
            Button("Connect an account…") { app.openSettings(.accounts) }
            Button("Other rclone remote…") {
                if case .remote(let name)? = now { remote = name } else { remote = "" }
                typing = place
            }
        } label: {
            HStack(spacing: Scale.Space.xs) {
                Text(verbatim: now.map(words) ?? (m.destsLoaded ? "Choose where…" : " "))
                    .lineLimit(1).truncationMode(.middle).frame(maxWidth: 320)
                Image(systemName: "chevron.up.chevron.down").accessibilityHidden(true)
            }
        }
        .menuStyle(.button).menuIndicator(.hidden).kitButton(.secondary, tokens).fixedSize()
        .help(Text(verbatim: now.map(Self.full) ?? "Choose where the copies go"))
    }

    private func words(_ dest: CardDest) -> String {
        if let known = app.cloud.words(dest) { return known }
        return switch dest {
        case .local(let path): BackupWords.place(path)
        case .remote(let name): name
        }
    }

    private static func inICloud(_ dest: CardDest?) -> Bool {
        if case .local(let path)? = dest { BackupWords.inICloud(path) } else { false }
    }

    private static func full(_ dest: CardDest) -> String {
        switch dest {
        case .local(let path): path
        case .remote(let name): name
        }
    }

    /// The name of a remote is typed: rclone has no chooser.
    @ViewBuilder private func typed(_ place: BackUpModel.Place) -> some View {
        if typing == place {
            HStack(spacing: Scale.Space.s) {
                KitField(placeholder: "name:folder", text: $remote, spoken: "rclone remote and folder", tokens: tokens)
                    .frame(width: 240)
                    .onSubmit { use(place) }
                Button("Use") { use(place) }.kitButton(.secondary, tokens).disabled(typedName.isEmpty)
                Button("Cancel") { typing = nil }.kitButton(.link, tokens)
                Text("A remote you set up with rclone").font(.scale(.label)).muted(tokens)
            }
        }
    }

    private var typedName: String { remote.trimmingCharacters(in: .whitespaces) }

    private func use(_ place: BackUpModel.Place) {
        guard !typedName.isEmpty else { return }
        m.choose(.remote(value: typedName), for: place)
        typing = nil
    }

    @ViewBuilder private func summary(_ p: BackupPlan) -> some View {
        if m.empty {
            NoticeLine(.info, "Nothing to back up with these choices.", tokens)
        } else {
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                if p.selected > 0 {
                    PlanLine(
                        tokens: tokens, name: "From the card",
                        value: "\(CardModel.plural(p.selected, "file")), \(CardModel.bytes(p.bytes)), to \(BackupWords.place(p.dest))")
                    if p.alreadyVerified > 0 {
                        PlanLine(tokens: tokens, name: "Already there", value: "\(CardModel.plural(p.alreadyVerified, "file")), checked before")
                    }
                }
                if let edits = p.edits, edits > 0 {
                    PlanLine(tokens: tokens, name: "Edits", value: CardModel.plural(edits, "photo"))
                }
                if let exports = p.exports, exports > 0 {
                    PlanLine(
                        tokens: tokens, name: "Exports",
                        value: "\(CardModel.plural(exports, "file")), \(CardModel.bytes(p.exportsBytes ?? 0)), to \(BackupWords.place(p.exportsDest ?? p.dest))")
                }
                if p.rejectsLeftOut + p.videosLeftOut > 0 {
                    PlanLine(
                        tokens: tokens, name: "Left out",
                        value: "\(CardModel.plural(p.rejectsLeftOut, "reject")), \(CardModel.plural(p.videosLeftOut, "video"))")
                }
            }
        }
    }

    // MARK: Result

    @ViewBuilder private func result(_ rep: BackupReport) -> some View {
        if rep.cancelled {
            AlertLine(
                tokens: tokens, kind: .info, text: "Stopped. What was copied stays; starting again does only the rest.",
                action: retry("Back up the rest"))
        }
        if !rep.failed.isEmpty {
            AlertLine(
                tokens: tokens, text: "\(CardModel.plural(rep.failed.count, "file")) could not be backed up:",
                action: rep.cancelled
                    ? nil : KitAction(rep.failed.count == 1 ? "Copy it again" : "Copy them again") { Task { await m.copyAgain() } })
            FileList(tokens: tokens, lines: rep.failed.map { PhotoCopies.reason($0) ?? CardModel.rowText($0) })
        }
        if !rep.cancelled && rep.failed.isEmpty {
            SuccessLine(tokens: tokens, text: "Backed up and checked: \(Self.copied(rep)).", draws: ran)
            // Its place is kept while the core is asked what is next.
            ZStack(alignment: .leading) {
                if let status = m.trip.flatMap(app.flow.fresh) {
                    FlowButtons(app: app, status: status, tokens: tokens).transition(policy.fadeIn)
                } else if let why = m.trip.flatMap({ app.flow.errors[$0] }) {
                    NoticeLine(.error, why, tokens)  // "Try again" is in the bar
                }
            }
            .frame(minHeight: KitButton.height)
        }
        HStack(spacing: Scale.Space.l) {
            if app.backingUpShown { Button("See all backups") { app.go(.backups) }.kitButton(.link, tokens) }
            Button("Back up again") { m.change() }.kitButton(.link, tokens).help("Go back to the choices")
        }
    }

    private static func copied(_ rep: BackupReport) -> String {
        var parts: [String] = []
        if rep.verified > 0 { parts.append(CardModel.plural(rep.verified, "file") + " from the card") }
        if let edits = rep.edits, edits > 0 { parts.append(CardModel.plural(edits, "edit")) }
        if let exports = rep.exports, exports > 0 { parts.append(CardModel.plural(exports, "export")) }
        return parts.isEmpty ? "nothing new" : parts.joined(separator: ", ")
    }
}
