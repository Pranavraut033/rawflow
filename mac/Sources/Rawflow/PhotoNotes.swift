// SPDX-License-Identifier: GPL-3.0-or-later
// The "Photo notes" fold above Look in the Edit column (new, not in Tauri): what the core says is wrong with the photo,
// each with a "Go to" button to the control that helps. The notes, their wording and their control are the core's.
import RawflowKit
import SwiftUI
import struct RawflowProtocol.Note
import enum RawflowProtocol.Severity

struct PhotoNotesFold: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var open = true
    /// The height of the notes last shown: held while the next photo's are read, so the panel moves once at most.
    @State private var height: CGFloat?
    @Environment(\.uiPolicy) private var policy

    /// Most rows shown; warnings first.
    private static let most = 4

    private var rows: [Note] {
        guard let notes = model.notes else { return [] }
        let all = notes.exposure + (notes.focus ?? [])
        return Array((all.filter { $0.severity == .warn } + all.filter { $0.severity != .warn }).prefix(Self.most))
    }

    /// The notes of a photo that can be checked have not arrived yet.
    private var waiting: Bool {
        model.notes == nil && !model.notesFailed && (model.opening || model.disabled == nil)
    }

    var body: some View {
        // Always there with an open photo, so nothing under it jumps when the notes arrive.
        if model.current != nil {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Disclosure(title: "Photo notes", open: $open, tokens: tokens)
                    if model.checkingFocus {
                        Text("Checking focus…").font(.scale(.caption)).foregroundStyle(tokens(.muted)).fixedSize()
                    }
                }
                if open {
                    list
                        .loading(waiting, label: "Checking this photo…") {
                            VStack(spacing: 0) {
                                ForEach(0..<max(1, Int((height ?? 0) / UIPolicy.minimumTarget)), id: \.self) { _ in
                                    SkeletonRow(tokens: tokens)
                                }
                            }
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { grow(to: $0) }
                        .frame(height: height, alignment: .top)
                        .clipped()
                        .transition(policy.fade)
                }
            }
            .panelFold(tokens)
        }
    }

    private func grow(to next: CGFloat) {
        guard !waiting, next != height else { return }
        if height == nil { height = next } else { policy.withMotion(.standard) { height = next } }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(rows, id: \.id) { row($0) }
            if rows.isEmpty {
                Text(verbatim: empty).foregroundStyle(tokens(.muted)).frame(minHeight: UIPolicy.minimumTarget)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var empty: String {
        if model.notes != nil { return "Nothing to note." }
        return model.notesFailed ? "This photo could not be checked." : "No notes for this photo."
    }

    private func row(_ note: Note) -> some View {
        let warn = note.severity == .warn
        let label = note.control.flatMap { model.controlLabel($0) }
        return HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
            Image(systemName: warn ? "exclamationmark.triangle.fill" : "info.circle")
                .foregroundStyle(warn ? tokens(.warning) : tokens(.muted))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: note.text).fixedSize(horizontal: false, vertical: true)
                if let control = note.control, let label {
                    Button { model.goTo(control) } label: { Text(verbatim: "Go to \(label)") }
                        .kitButton(.link, tokens)
                        .disabled(model.controlsOff)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, Scale.Space.xs)
        .accessibilityElement(children: .contain)
    }
}
