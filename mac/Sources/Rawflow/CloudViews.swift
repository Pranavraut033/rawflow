// SPDX-License-Identifier: GPL-3.0-or-later
// The Cloud accounts section of Settings and the album upload under an export's result. The state is `CloudModel`. Text from
// data uses `Text(verbatim:)`.
import RawflowKit
import SwiftUI

struct CloudAccounts: View {
    @Bindable var m: CloudModel
    let tokens: Tokens
    @State private var own = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            if let places = m.places {
                if places.icloud != nil { row("iCloud Drive", "On this Mac") }
                ForEach(places.accounts, id: \.name) { row($0.label, $0.name) }
                if places.icloud == nil && places.accounts.isEmpty { Text("No accounts yet").muted(tokens) }
            }
            if let why = m.failed {
                AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await m.load() } })
            }
            if m.signIn.running {
                HStack(spacing: Scale.Space.m) {
                    ProgressView().controlSize(.small).accessibilityHidden(true)
                    Text(verbatim: "Finish signing in to \(CloudModel.name(m.provider)) in your browser.")
                    Button("Cancel") { m.stopSignIn() }.kitButton(.secondary, tokens, busy: m.stopping)
                }
            } else {
                Menu {
                    ForEach(CloudModel.providers, id: \.id) { p in
                        Button { Task { await m.connect(p.id) } } label: { Text(verbatim: p.name) }
                    }
                } label: {
                    HStack(spacing: Scale.Space.xs) {
                        Text("Connect an account")
                        Image(systemName: "chevron.up.chevron.down").accessibilityHidden(true)
                    }
                }
                .menuStyle(.button).menuIndicator(.hidden).kitButton(.secondary, tokens).fixedSize()
                .help("Sign in to a cloud provider in your browser")
                if let why = m.signIn.error { NoticeLine(.error, why, tokens) }
            }
            Text("Google Photos takes exported JPEGs only. The others can hold backups. If Google refuses the sign-in, use your own Google client.").font(.scale(.caption)).muted(tokens)
            Button {
                policy.easeIfClicked(own ? .exit : .standard) { own.toggle() }
            } label: {
                HStack(spacing: Scale.Space.xs) {
                    Image(systemName: "chevron.right").rotationEffect(.degrees(own ? 90 : 0)).accessibilityHidden(true)
                    Text("Use my own Google client")
                }
            }
            .kitButton(.link, tokens)
            .accessibilityValue(own ? "Open" : "Closed")
            .help("For Google Drive and Google Photos, when Google refuses the sign-in")
            if own {
                KitField(placeholder: "Client ID", text: $m.clientId, tokens: tokens)
                SecureField("Client secret", text: $m.clientSecret).textFieldStyle(.roundedBorder)
                Text("From your project in the Google Cloud console, of the type Desktop app. Fill in both, then connect.")
                    .font(.scale(.caption)).muted(tokens)
            }
        }
        .task { await m.load() }
    }

    private func row(_ label: String, _ name: String) -> some View {
        HStack(spacing: Scale.Space.s) {
            Text(verbatim: label).frame(width: 140, alignment: .leading)
            Text(verbatim: name).muted(tokens).lineLimit(1).truncationMode(.middle)
            Spacer(minLength: 0)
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
