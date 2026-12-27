// SPDX-License-Identifier: GPL-3.0-or-later
// The "Photo notes" line at the top of Look and Fine-tune (new, not in Tauri): how many things the core says are wrong with
// the photo; open, each with a "Go to" button to the control that helps. The notes, their wording and their control are the core's.
import RawflowKit
import SwiftUI
import struct RawflowProtocol.Note
import enum RawflowProtocol.Severity

struct PhotoNotesFold: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    /// The height of the notes last shown: held while the next photo's are read, so the panel moves once at most.
    /// Not animated: a key can switch the photo.
    @State private var height: CGFloat?
    @Environment(\.uiPolicy) private var policy

    /// Its name in `EditModel.openSections` and `panelStops`. Closed until opened, then kept for the app run.
    static let section = "notes"

    private var open: Bool { model.openSections.contains(Self.section) }

    /// "Photo notes · 2"; no number before the notes are read.
    private var title: String { model.notes == nil ? "Photo notes" : "Photo notes · \(model.notesShown.count)" }

    /// The notes of a photo that can be checked have not arrived yet.
    private var waiting: Bool {
        model.notes == nil && !model.notesFailed && (model.opening || model.disabled == nil)
    }

    var body: some View {
        // Always there with an open photo, so nothing under it jumps when the notes arrive.
        if model.current != nil {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Disclosure(title: title, open: model.open(Self.section), tokens: tokens).panelStop(nil)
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
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { if !waiting { height = $0 } }
                        .frame(height: height, alignment: .top)
                        .clipped()
                        .transition(policy.fade)
                }
            }
            .panelFold(tokens)
            .environment(\.panelSection, Self.section)
        }
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(model.notesShown, id: \.id) { row($0) }
            if model.notesShown.isEmpty {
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
        let label = model.noteLabel(note)
        return HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
            Image(systemName: warn ? "exclamationmark.triangle.fill" : "info.circle")
                .foregroundStyle(warn ? tokens(.warning) : tokens(.muted))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: note.text).fixedSize(horizontal: false, vertical: true)
                if let control = note.control, let label {
                    Button { model.goTo(control) } label: { Text(verbatim: "Go to \(label)") }
                        .kitButton(.link, tokens)
                        .panelStop(note.id, ring: tokens)
                        .onPanelKey {
                            if $0 == .enter { model.goTo(control) }
                            return $0 == .enter
                        }
                        .disabled(model.controlsOff)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, Scale.Space.xs)
        .accessibilityElement(children: .contain)
    }
}
