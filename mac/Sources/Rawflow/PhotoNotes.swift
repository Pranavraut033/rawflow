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

    /// Most rows shown; warnings first.
    private static let most = 4

    private var rows: [Note] {
        guard let notes = model.notes else { return [] }
        let all = notes.exposure + (notes.focus ?? [])
        return Array((all.filter { $0.severity == .warn } + all.filter { $0.severity != .warn }).prefix(Self.most))
    }

    var body: some View {
        // Calm when there is nothing to say: no fold at all.
        if !rows.isEmpty || model.checkingFocus {
            VStack(alignment: .leading, spacing: 2) {
                Disclosure(title: "Photo notes", open: $open, tokens: tokens).font(.headline)
                if open {
                    ForEach(rows, id: \.id) { row($0) }
                    if model.checkingFocus {
                        Text("Checking focus…").foregroundStyle(tokens(.muted)).padding(.vertical, 2)
                    }
                }
            }
            .padding(.horizontal, PanelView.rowPadding)
            .padding(.vertical, 4)
        }
    }

    private func row(_ note: Note) -> some View {
        let warn = note.severity == .warn
        let label = note.control.flatMap { model.controlLabel($0) }
        return HStack(alignment: .top, spacing: 6) {
            Image(systemName: warn ? "exclamationmark.triangle.fill" : "info.circle")
                .foregroundStyle(warn ? tokens(.warning) : tokens(.muted))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: note.text).fixedSize(horizontal: false, vertical: true)
                if let control = note.control, let label {
                    Button { model.goTo(control) } label: { Text(verbatim: "Go to \(label)") }
                        .buttonStyle(.borderless).font(.caption).foregroundStyle(tokens(.accent))
                        .disabled(model.disabled != nil)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .contain)
    }
}
