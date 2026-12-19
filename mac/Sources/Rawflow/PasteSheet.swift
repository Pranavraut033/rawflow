// SPDX-License-Identifier: GPL-3.0-or-later
// "Choose what to paste" (Tauri `edit/PastePicker.tsx`, S05 §2.7): clipboard history picker (pinned first, then
// most recent first, with pin toggles) plus one switch per group. The six default groups are on the first time;
// the choice is kept (`paste_groups`). Opened from Edit and from Library.
import RawflowKit
import struct RawflowProtocol.ClipboardEntry
import enum RawflowProtocol.Group
import enum RawflowProtocol.JSON
import SwiftUI

extension Group {
    /// S05 §3.2: the groups pasted by default.
    static let defaultPaste: [Group] = [.preset, .light, .wb, .colour, .detail, .effects]
}

struct PasteSheet: View {
    let tokens: Tokens
    /// The confirm button's text: "Paste", or "Paste to 3 photos".
    let action: String
    /// Local clipboard history (pinned first, then most recent first). Empty when applying current photo's edits.
    let history: [ClipboardEntry]
    let historyError: String?
    let onTogglePin: ((Int) -> Void)?
    let onRemove: ((Int) -> Void)?
    let onConfirm: ([Group], JSON?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var ticked: Set<Group>
    @State private var selectedIndex: Int = 0

    private static let all: [(Group, String)] = [
        (.preset, "Preset and strength"), (.light, "Light and tone curve"), (.wb, "White balance"),
        (.colour, "Colour"), (.detail, "Detail"), (.effects, "Effects"), (.geometry, "Geometry"),
        (.optics, "Optics"), (.normalize, "Auto normalisation"),
    ]

    init(
        initial: [Group], tokens: Tokens, action: String,
        history: [ClipboardEntry] = [], historyError: String? = nil,
        onTogglePin: ((Int) -> Void)? = nil, onRemove: ((Int) -> Void)? = nil,
        onConfirm: @escaping ([Group], JSON?) -> Void
    ) {
        _ticked = State(initialValue: Set(initial))
        self.tokens = tokens
        self.action = action
        self.history = history
        self.historyError = historyError
        self.onTogglePin = onTogglePin
        self.onRemove = onRemove
        self.onConfirm = onConfirm
    }

    private var pickedDoc: JSON? {
        guard !history.isEmpty else { return nil }
        let idx = min(max(0, selectedIndex), history.count - 1)
        return try? JSON(encoding: history[idx].doc)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Choose what to paste").font(.headline)
            if !history.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Clipboard history").font(.subheadline).foregroundStyle(tokens(.muted))
                    ScrollView {
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(Array(history.enumerated()), id: \.offset) { index, entry in
                                historyRow(index: index, entry: entry)
                            }
                        }
                    }
                    .frame(maxHeight: 160)
                    if let historyError {
                        Text(verbatim: historyError).font(.caption).foregroundStyle(tokens(.danger))
                    }
                }
                Divider()
            }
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
                Button {
                    onConfirm(Self.all.map(\.0).filter(ticked.contains), pickedDoc)
                } label: { Text(verbatim: action) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(ticked.isEmpty)
            }
        }
        .padding(16)
        .frame(width: history.isEmpty ? 320 : 380)
        .foregroundStyle(tokens(.text))
        .onChange(of: history.count) { _, count in
            if count > 0, selectedIndex >= count { selectedIndex = count - 1 }
        }
    }

    private func historyRow(index: Int, entry: ClipboardEntry) -> some View {
        let selected = index == min(max(0, selectedIndex), max(0, history.count - 1))
        let pinned = entry.pinned == true
        return HStack(spacing: 6) {
            Button {
                selectedIndex = index
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(selected ? tokens(.accent) : tokens(.muted))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: entry.label).lineLimit(1)
                        Text(verbatim: entry.time).font(.caption2).foregroundStyle(tokens(.muted))
                    }
                    Spacer(minLength: 4)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            if let onTogglePin {
                Button {
                    onTogglePin(index)
                } label: {
                    Image(systemName: pinned ? "pin.fill" : "pin")
                        .foregroundStyle(pinned ? tokens(.accent) : tokens(.muted))
                }
                .buttonStyle(.borderless)
                .help(pinned ? "Unpin" : "Pin")
                .accessibilityLabel(pinned ? "Unpin clipboard entry" : "Pin clipboard entry")
            }
            if let onRemove {
                Button {
                    onRemove(index)
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption)
                        .foregroundStyle(tokens(.muted))
                }
                .buttonStyle(.borderless)
                .help("Remove")
                .accessibilityLabel("Remove clipboard entry")
            }
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 4)
        .background(selected ? tokens(.surface) : Color.clear, in: .rect(cornerRadius: 6))
    }
}
