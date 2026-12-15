// SPDX-License-Identifier: GPL-3.0-or-later
// "Choose what to paste" (Tauri `edit/PastePicker.tsx`, S05 §2.7): one switch per group of the copied edit. The six
// default groups are on the first time; the choice is kept (`paste_groups`). Opened from Edit and from Library.
import RawflowKit
import enum RawflowProtocol.Group
import SwiftUI

extension Group {
    /// S05 §3.2: the groups pasted by default.
    static let defaultPaste: [Group] = [.preset, .light, .wb, .colour, .detail, .effects]
}

struct PasteSheet: View {
    let tokens: Tokens
    /// The confirm button's text: "Paste", or "Paste to 3 photos".
    let action: String
    let onConfirm: ([Group]) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var ticked: Set<Group>

    private static let all: [(Group, String)] = [
        (.preset, "Preset and strength"), (.light, "Light and tone curve"), (.wb, "White balance"),
        (.colour, "Colour"), (.detail, "Detail"), (.effects, "Effects"), (.geometry, "Geometry"),
        (.optics, "Optics"), (.normalize, "Auto normalisation"),
    ]

    init(initial: [Group], tokens: Tokens, action: String, onConfirm: @escaping ([Group]) -> Void) {
        _ticked = State(initialValue: Set(initial))
        self.tokens = tokens
        self.action = action
        self.onConfirm = onConfirm
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Choose what to paste").font(.headline)
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Self.all, id: \.0) { group, label in
                    Toggle(
                        isOn: Binding(
                            get: { ticked.contains(group) },
                            set: { if $0 { ticked.insert(group) } else { ticked.remove(group) } })
                    ) { Text(verbatim: label) }
                }
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button { onConfirm(Self.all.map(\.0).filter(ticked.contains)) } label: { Text(verbatim: action) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(ticked.isEmpty)
            }
        }
        .padding(16)
        .frame(width: 320)
        .foregroundStyle(tokens(.text))
    }
}
