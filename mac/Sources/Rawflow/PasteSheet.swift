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
    /// The thumbnail of the photo with this hash; nil when there is none.
    let thumbnail: @MainActor (String) async -> NSImage?
    /// The groups, the picked copy and the photo it came from.
    let onConfirm: ([Group], JSON?, String?) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var ticked: Set<Group>
    /// The picked entry; the first one until a row is clicked, and when the picked one is removed.
    @State private var picked: String?
    @Environment(\.uiPolicy) private var policy

    private static let all: [(Group, String)] = [
        (.preset, "Preset and strength"), (.light, "Light and tone curve"), (.wb, "White balance"),
        (.colour, "Colour"), (.detail, "Detail"), (.effects, "Effects"), (.geometry, "Geometry"),
        (.optics, "Optics"), (.normalize, "Auto normalisation"), (.retouch, "Retouch"), (.local, "Masks"),
    ]

    init(
        initial: [Group], tokens: Tokens, action: String,
        history: [ClipboardEntry] = [], historyError: String? = nil,
        onTogglePin: ((Int) -> Void)? = nil, onRemove: ((Int) -> Void)? = nil,
        thumbnail: @escaping @MainActor (String) async -> NSImage? = { _ in nil },
        onConfirm: @escaping ([Group], JSON?, String?) -> Void
    ) {
        _ticked = State(initialValue: Set(initial))
        self.tokens = tokens
        self.action = action
        self.history = history
        self.historyError = historyError
        self.onTogglePin = onTogglePin
        self.onRemove = onRemove
        self.thumbnail = thumbnail
        self.onConfirm = onConfirm
    }

    private struct Row: Identifiable {
        let id: String
        let index: Int
        let entry: ClipboardEntry
    }

    /// The history with an id that follows an entry when it is pinned or another goes, so rows glide to their place.
    private var rows: [Row] {
        var seen: [String: Int] = [:]
        return history.enumerated().map { index, entry in
            let key = "\(entry.time)|\(entry.label)"
            let n = seen[key, default: 0]
            seen[key] = n + 1
            return Row(id: "\(key)|\(n)", index: index, entry: entry)
        }
    }

    private var selected: Row? {
        let rows = rows
        return rows.first { $0.id == picked } ?? rows.first
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.l) {
            PageTitle("Choose what to paste", tokens)
            if !history.isEmpty {
                VStack(alignment: .leading, spacing: Scale.Space.s) {
                    SectionLabel("Clipboard history", tokens)
                    ScrollView {
                        VStack(alignment: .leading, spacing: Scale.Space.xs) {
                            ForEach(rows) { row in
                                historyRow(row, selected: row.id == selected?.id).transition(policy.fade)
                            }
                        }
                        .motion(.move, value: rows.map(\.id))
                    }
                    .frame(maxHeight: 160)
                    if let historyError { NoticeLine(.error, historyError, tokens) }
                }
                Divider().overlay(Rectangle().fill(tokens(.line)))
            }
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                SectionLabel("Include", tokens)
                ForEach(Self.all, id: \.0) { group, label in
                    Toggle(
                        isOn: Binding(
                            get: { ticked.contains(group) },
                            set: { if $0 { ticked.insert(group) } else { ticked.remove(group) } })
                    ) { Text(verbatim: label) }
                }
            }
            HStack(spacing: Scale.Space.s) {
                Spacer()
                Button("Cancel") { dismiss() }.kitButton(.secondary, tokens).keyboardShortcut(.cancelAction)
                Button {
                    onConfirm(
                        Self.all.map(\.0).filter(ticked.contains), selected.flatMap { try? JSON(encoding: $0.entry.doc) },
                        selected?.entry.source)
                } label: { Text(verbatim: action) }
                    .kitButton(.primary, tokens)
                    .keyboardShortcut(.defaultAction)
                    .disabled(ticked.isEmpty)
                    .help(ticked.isEmpty ? "Tick at least one thing to paste" : "")
            }
        }
        .sheetPage(tokens)
    }

    private func historyRow(_ row: Row, selected: Bool) -> some View {
        let pinned = row.entry.pinned == true
        return HStack(spacing: Scale.Space.xs) {
            Button {
                picked = row.id
            } label: {
                HStack(spacing: Scale.Space.s) {
                    SourceThumb(source: row.entry.source, tokens: tokens, load: thumbnail)
                    Image(systemName: selected ? "checkmark.circle.fill" : "circle").accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(verbatim: row.entry.label).lineLimit(1)
                        Text(verbatim: row.entry.time).font(.scale(.caption))
                            .foregroundStyle(tokens(selected ? .onAccent : .muted))
                    }
                }
                .padding(.vertical, Scale.Space.xs)
            }
            .kitButton(.row(on: selected), tokens)
            .accessibilityAddTraits(selected ? .isSelected : [])
            if let onTogglePin {
                Button {
                    onTogglePin(row.index)
                } label: {
                    Image(systemName: pinned ? "pin.fill" : "pin")
                        .foregroundStyle(pinned ? tokens(.accent) : tokens(.muted))
                }
                .kitButton(.icon(), tokens)
                .help(pinned ? "Unpin" : "Pin")
                .accessibilityLabel(pinned ? "Unpin clipboard entry" : "Pin clipboard entry")
            }
            if let onRemove {
                Button("Remove clipboard entry", systemImage: "xmark") { onRemove(row.index) }
                    .kitButton(.icon(), tokens)
                    .help("Remove")
            }
        }
    }
}

/// The photo a history entry was copied from, or a placeholder of the same size. Decorative: the label names the photo.
struct SourceThumb: View {
    let source: String?
    let tokens: Tokens
    var width: CGFloat = 40
    var height: CGFloat = 40
    let load: @MainActor (String) async -> NSImage?
    @State private var image: NSImage?

    var body: some View {
        Rectangle().fill(tokens(.surface))
            .overlay {
                if let image {
                    Image(nsImage: image).resizable().scaledToFill()
                } else {
                    Image(systemName: "photo").foregroundStyle(tokens(.muted))
                }
            }
            .frame(width: width, height: height)
            .clipShape(.rect(cornerRadius: Scale.Radius.small))
            .accessibilityHidden(true)
            .task(id: source) {
                image = nil
                guard let source else { return }
                let loaded = await load(source)
                if !Task.isCancelled { image = loaded }
            }
    }
}
