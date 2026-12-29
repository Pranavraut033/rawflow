// SPDX-License-Identifier: GPL-3.0-or-later
// The Accounts tab of Settings and the album upload under an export's result. The state is `CloudModel`. Text from
// data uses `Text(verbatim:)`.
import RawflowKit
import struct RawflowProtocol.CloudAccount
import enum RawflowProtocol.CloudProvider
import SwiftUI

struct CloudAccounts: View {
    @Bindable var m: CloudModel
    let tokens: Tokens
    @State private var more = false
    @State private var own = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let why = m.failed {
                AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await m.load() } })
                    .padding(.top, Scale.Space.m)
            }
            if m.app.backingUpShown {
                icloud
                SettingsRule(tokens: tokens)
            }
            provider(.googlePhotos).litRow(.googlePhotos, m.app, tokens)
            if showsPlaces {
                SettingsRule(tokens: tokens)
                morePlaces
            }
            SettingsRule(tokens: tokens)
            ownClient
            Text(verbatim: "Google Photos takes exported JPEGs only. \(showsPlaces ? "The others can hold backups. " : "")"
                    + "If Google refuses the sign-in, use your own Google client."
            )
                .font(.scale(.caption)).muted(tokens).padding(.top, Scale.Space.s)
        }
        .task { await m.load() }
        // Open for a link to it, and for a sign-in in it that is going on or failed.
        .onChange(of: m.app.settingsRow, initial: true) { if m.app.settingsRow == .accounts { more = true } }
        .onChange(of: m.signIn.running, initial: true) {
            if m.provider != .googlePhotos && (m.signIn.running || m.signIn.error != nil) { more = true }
        }
    }

    /// Only backups use these, so they show with them; a sign-in to one that is going on can still be stopped.
    private var showsPlaces: Bool { m.app.backingUpShown || m.signIn.running && m.provider != .googlePhotos }

    private var morePlaces: some View {
        SettingsFold(
            title: connected > 0 ? "More places · \(connected) connected" : "More places", open: $more,
            help: "Google Drive, OneDrive, Dropbox, Box and pCloud", tokens: tokens
        ) {
            ForEach(CloudModel.providers.filter { $0.id != .googlePhotos }, id: \.id) { p in
                SettingsRule(tokens: tokens)
                provider(p.id)
            }
            ForEach(others, id: \.name) { account in
                SettingsRule(tokens: tokens)
                SettingRow(
                    icon: "externaldrive.connected.to.line.below", name: account.label,
                    about: "Connected: \(account.name). Set up outside rawflow.", tokens: tokens
                ) {}
            }
        }
        .litRow(.accounts, m.app, tokens)
    }

    private var others: [CloudAccount] { (m.places?.accounts ?? []).filter { $0.provider == nil } }
    private var connected: Int { (m.places?.accounts ?? []).filter { $0.provider != .googlePhotos }.count }

    private var icloud: some View {
        let places = m.places
        return SettingRow(
            icon: "icloud", name: "iCloud Drive",
            about: places == nil
                ? (m.failed == nil ? "Looking…" : "Not known")
                : places?.icloud == nil
                    ? "Off on this Mac. Turn on iCloud Drive in System Settings." : "It uses the account of this Mac.",
            tokens: tokens
        ) {
            if places?.icloud != nil { DoneLabel("Ready", tokens) }
        }
    }

    private func provider(_ id: CloudProvider) -> some View {
        let name = CloudModel.name(id)
        let names = (m.places?.accounts ?? []).filter { $0.provider == id }.map(\.name)
        let mine = m.provider == id
        let running = mine && m.signIn.running
        // Nothing is "not connected" before the accounts were read.
        let state =
            !names.isEmpty
            ? "Connected: \(names.joined(separator: ", "))"
            : m.failed != nil ? "Not known" : m.places == nil ? "Looking…" : "Not connected"
        return SettingRow(
            icon: id == .googlePhotos ? "photo.stack" : "cloud", name: name,
            about: running ? "Finish signing in in your browser." : state, error: mine ? m.signIn.error : nil,
            tokens: tokens
        ) {
            if running {
                HStack(spacing: Scale.Space.s) {
                    ProgressView().controlSize(.small).accessibilityHidden(true)
                    Button("Cancel") { m.stopSignIn() }.kitButton(.secondary, tokens, busy: m.stopping)
                        .accessibilityLabel(Text(verbatim: "Cancel signing in to \(name)"))
                }
            } else {
                Button(names.isEmpty ? "Connect" : "Connect another") { Task { await m.connect(id) } }
                    .kitButton(.secondary, tokens)
                    .disabled(m.signIn.running)
                    .accessibilityLabel(Text(verbatim: "Connect \(name)"))
                    .help(m.signIn.running ? "One sign-in at a time" : "Sign in in your browser")
            }
        }
    }

    private var ownClient: some View {
        SettingsFold(
            title: "Use my own Google client", open: $own,
            help: "For \(showsPlaces ? "Google Drive and Google Photos" : "Google Photos"), when Google refuses the sign-in", tokens: tokens
        ) {
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                KitField(placeholder: "Client ID", text: $m.clientId, tokens: tokens)
                SecureField("Client secret", text: $m.clientSecret).textFieldStyle(.roundedBorder)
                Text("From your project in the Google Cloud console, of the type Desktop app. Fill in both, then connect.")
                    .font(.scale(.caption)).muted(tokens)
            }
            .padding(.leading, SettingsMetrics.icon + Scale.Space.m)
        }
    }
}

/// What became of the exports sent to Google Photos.
struct AlbumUploads: View {
    let app: AppModel
    let m: CloudModel
    let tokens: Tokens

    var body: some View { ForEach(m.uploads) { row($0) } }

    @ViewBuilder private func row(_ up: AlbumUpload) -> some View {
        switch up.run {
        case .idle:
            Button { m.send(up) } label: { Text(verbatim: "Add to \"\(up.album)\" in Google Photos") }
                .kitButton(.secondary, tokens)
        case .running(let job):
            RunningLine(
                app: app, tokens: tokens, label: "Adding to \"\(up.album)\" in Google Photos…", unit: " files", job: job,
                stopping: up.stopping, cancel: { m.stop(up) })
        case .done(let r):
            if !r.failed.isEmpty {
                VStack(alignment: .leading, spacing: Scale.Space.s) {
                    AlertLine(
                        tokens: tokens, text: "\(CardModel.plural(r.failed.count, "file")) could not be added to \"\(r.album)\":",
                        action: KitAction("Try again") { m.send(up) })
                    FileList(tokens: tokens, lines: r.failed.map { $0.joined(separator: ": ") })
                }
            } else if r.cancelled {
                AlertLine(
                    tokens: tokens, kind: .info, text: "Stopped. \(counts(r.uploaded, r.alreadyThere))",
                    action: KitAction("Add the rest") { m.send(up) })
            } else {
                NoticeLine(.success, "Google Photos, \"\(r.album)\": \(counts(r.uploaded, r.alreadyThere))", tokens)
            }
        case .failed(let why):
            AlertLine(
                tokens: tokens, text: "The photos were not added to \"\(up.album)\" in Google Photos. \(why)",
                action: KitAction("Try again") { m.send(up) })
        }
    }

    private func counts(_ added: Int, _ there: Int) -> String {
        "\(CardModel.plural(added, "photo")) added" + (there > 0 ? ", \(there) already there." : ".")
    }
}
