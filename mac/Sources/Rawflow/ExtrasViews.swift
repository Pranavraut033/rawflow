// SPDX-License-Identifier: GPL-3.0-or-later
// The Extras tab of Settings: what each optional download is for, its size, licence and state. The state is
// `ExtrasModel`. Text from data uses `Text(verbatim:)`.
import RawflowKit
import struct RawflowProtocol.ModelInfo
import SwiftUI

struct ExtrasList: View {
    @Bindable var m: ExtrasModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            Text("Optional downloads that run on this Mac, also offline. Your photos are not uploaded.")
                .font(.scale(.caption)).muted(tokens)
            if let why = m.failed {
                AlertLine(tokens: tokens, text: why, action: KitAction("Try again") { Task { await m.load() } })
            }
            if let models = m.models {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(models, id: \.id) { model in
                        SettingsRule(tokens: tokens)
                        HStack(alignment: .top, spacing: Scale.Space.m) {
                            Image(systemName: Self.icon(model.id)).muted(tokens).frame(width: SettingsMetrics.icon)
                                .accessibilityHidden(true)
                            ExtrasRow(m: m, model: model, tokens: tokens)
                        }
                        .padding(.vertical, Scale.Space.m)
                        .litRow(.extra(model.id), m.app, tokens)
                    }
                }
            } else if m.failed == nil {
                SkeletonRow(tokens: tokens)
            }
        }
        .padding(.top, Scale.Space.m)
        .task { await m.load() }
        .alert(
            Text(verbatim: "Remove \"\(m.leaving?.name ?? "")\"?"),
            isPresented: Binding(get: { m.leaving != nil }, set: { if !$0 { m.leaving = nil } }), presenting: m.leaving
        ) { model in
            Button("Cancel", role: .cancel) {}.keyboardShortcut(.defaultAction)
            Button("Remove", role: .destructive) { Task { await m.remove(model) } }
        } message: { model in
            Text(verbatim: ExtrasModel.sentence(model))
        }
    }

    private static func icon(_ id: String) -> String {
        switch id {
        case "clip": "photo"
        case "subject": "person.crop.rectangle"
        case "animals": "pawprint"
        default: "shippingbox"
        }
    }
}

/// One download: what it is for, its size and licence, and the one thing to do about it. Also in the Masks tool.
struct ExtrasRow: View {
    let m: ExtrasModel
    let model: ModelInfo
    let tokens: Tokens

    var body: some View {
        let mine = m.asked == model.id
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(alignment: .top, spacing: Scale.Space.s) {
                VStack(alignment: .leading, spacing: Scale.Space.xs) {
                    Text(verbatim: model.name).fontWeight(.semibold)
                    VStack(alignment: .leading, spacing: Scale.Space.xs) {
                        Text(verbatim: model.purpose)
                        Text(verbatim: "\(Navigation.megabytes(model.bytes)) MB · Licence: \(model.license)")
                            .help(Text(verbatim: "Downloaded from \(model.source)"))
                    }
                    .font(.scale(.caption)).muted(tokens).fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                if !(mine && m.run.running) { state }
            }
            if mine {
                if m.run.running {
                    RunningLine(
                        app: m.app, tokens: tokens, label: "Downloading…", job: m.run.job, stopping: m.stopping,
                        cancel: m.stop)
                } else if let why = m.run.error {
                    AlertLine(
                        tokens: tokens, text: why, action: KitAction("Try again") { Task { await m.download(model) } })
                }
            }
        }
    }

    /// The state in words, with the one thing to do about it.
    @ViewBuilder private var state: some View {
        switch model.state {
        case .notInstalled:
            // After a failure "Try again" stands below.
            if m.asked != model.id || m.run.error == nil {
                Button("Download") { Task { await m.download(model) } }.kitButton(.secondary, tokens)
                    .disabled(m.run.running)
                    .accessibilityLabel(Text(verbatim: "Download \(model.name)"))
                    .help(m.run.running ? "One download at a time" : "Download it once; it stays on this Mac")
            }
        case .installed:
            HStack(spacing: Scale.Space.s) {
                DoneLabel("Installed", tokens)
                Button("Remove…") { m.leaving = model }
                    .kitButton(.secondary, tokens, busy: m.removing == model.id)
                    .accessibilityLabel(Text(verbatim: "Remove \(model.name)…"))
                    .help("Delete this download. You are asked first.")
            }
        case .downloading:
            HStack(spacing: Scale.Space.s) {
                Text("Another rawflow is downloading it").muted(tokens)
                Button("Check again") { Task { await m.load() } }.kitButton(.link, tokens).help("Read its state again")
            }
        case .unavailable: Text("Not available in this build").muted(tokens)
        }
    }
}
