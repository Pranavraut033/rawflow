// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit column's Details tab (new, not in Tauri): the photo's file and camera facts as the core lists them
// (`library_details`), "Important" first, then "All (A–Z)" under a filter field. Layout and input only: the rows,
// their order and their text are the core's; the filter only hides rows on screen.
import RawflowKit
import struct RawflowProtocol.Detail2
import struct RawflowProtocol.Details
import SwiftUI

struct DetailsPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @State private var filter = ""
    @FocusState private var filtering: Bool

    /// Width of the label column, the same on every row so the values line up.
    private static let labelWidth: CGFloat = 110

    var body: some View {
        Group {
            if let details = model.details {
                content(details)
            } else if model.current?.path == nil {
                StateCard(
                    tokens: tokens, icon: "externaldrive.badge.xmark", title: "No details",
                    message: "This photo's file is not available. Connect its drive to see them.")
            } else if model.detailsFailed {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger, title: "No details",
                    message: "The details of this photo could not be read.",
                    action: KitAction("Try again") { Task { await model.loadDetails() } })
            } else {
                Color.clear
            }
        }
        .loading(loading, label: "Reading the details…") { skeleton }
        // Each photo (and its hash, once known) reads its own rows; the tab is only in the tree while it is open.
        .task(id: model.hash ?? model.current?.path) { await model.loadDetails() }
    }

    private var loading: Bool { model.details == nil && !model.detailsFailed && model.current?.path != nil }

    private var skeleton: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            Skeleton(tokens: tokens).frame(width: Self.labelWidth, height: Scale.Text.body.rawValue)
            ForEach(0..<12, id: \.self) { _ in
                HStack(spacing: Scale.Space.s) {
                    SkeletonText(tokens: tokens).frame(width: Self.labelWidth)
                    SkeletonText(tokens: tokens)
                }
                .padding(.vertical, Scale.Space.xs / 2)
            }
        }
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, Scale.Space.s)
    }

    private func content(_ details: Details) -> some View {
        let shown = details.all.filter {
            filter.isEmpty || $0.label.localizedCaseInsensitiveContains(filter)
                || $0.value.localizedCaseInsensitiveContains(filter)
        }
        return VStack(alignment: .leading, spacing: Scale.Space.l) {
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                SectionLabel("Important", tokens)
                rows(details.important)
            }
            VStack(alignment: .leading, spacing: Scale.Space.s) {
                SectionLabel("All (A–Z)", tokens)
                filterField
                if shown.isEmpty {
                    HStack {
                        Text(verbatim: "No detail matches “\(filter)”.").foregroundStyle(tokens(.muted))
                        Button("Clear filter") { filter = "" }.kitButton(.link, tokens)
                    }
                } else {
                    rows(shown)
                }
            }
        }
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, Scale.Space.s)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var filterField: some View {
        HStack(spacing: Scale.Space.xs) {
            Image(systemName: "line.3.horizontal.decrease").foregroundStyle(tokens(.muted)).accessibilityHidden(true)
            TextField("Filter", text: $filter).textFieldStyle(.plain).focused($filtering)
            // The slot stays, so the field keeps its height.
            Button("Clear filter", systemImage: "xmark.circle.fill") { filter = "" }
                .kitButton(.icon(), tokens).help("Clear filter")
                .opacity(filter.isEmpty ? 0 : 1)
                .disabled(filter.isEmpty)
                .accessibilityHidden(filter.isEmpty)
        }
        .padding(.leading, Scale.Space.s)
        .overlay {
            RoundedRectangle(cornerRadius: Scale.Radius.small)
                .strokeBorder(tokens(filtering ? .accent : .line), lineWidth: filtering ? 2 : 1)
                .allowsHitTesting(false)
        }
    }

    private func rows(_ rows: [Detail2]) -> some View {
        VStack(spacing: 0) {
            ForEach(rows, id: \.label) { row in
                HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
                    Text(verbatim: row.label)
                        .foregroundStyle(tokens(.muted))
                        .frame(width: Self.labelWidth, alignment: .leading)
                    Text(verbatim: row.value)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.vertical, Scale.Space.xs)
                .hoverRow(tokens, cornerRadius: Scale.Radius.small)
            }
        }
    }
}
