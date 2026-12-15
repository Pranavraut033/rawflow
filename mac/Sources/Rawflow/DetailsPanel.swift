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

    /// Width of the label column, the same on every row so the values line up.
    private static let labelWidth: CGFloat = 110

    var body: some View {
        Group {
            if let details = model.details {
                content(details)
            } else if model.current == nil {
                StateCard(tokens: tokens) { Text("Open a photo to see its details").foregroundStyle(tokens(.muted)) }
            } else if model.detailsFailed {
                StateCard(tokens: tokens) {
                    Text("The details could not be read.").foregroundStyle(tokens(.muted))
                    Button("Try again") { Task { await model.loadDetails() } }
                }
            } else {
                StateCard(tokens: tokens) {
                    ProgressView()
                    Text("Reading details").foregroundStyle(tokens(.muted))
                }
            }
        }
        // Each photo (and its hash, once known) reads its own rows; the tab is only in the tree while it is open.
        .task(id: model.hash ?? model.current?.path) { await model.loadDetails() }
    }

    private func content(_ details: Details) -> some View {
        let shown = details.all.filter {
            filter.isEmpty || $0.label.localizedCaseInsensitiveContains(filter)
                || $0.value.localizedCaseInsensitiveContains(filter)
        }
        return VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Important").font(.headline)
                grid(details.important)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text("All (A–Z)").font(.headline)
                TextField("Filter", text: $filter).textFieldStyle(.roundedBorder).controlSize(.small)
                if shown.isEmpty {
                    Text("No match").foregroundStyle(tokens(.muted))
                } else {
                    grid(shown)
                }
            }
        }
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func grid(_ rows: [Detail2]) -> some View {
        Grid(alignment: .topLeading, horizontalSpacing: 8, verticalSpacing: 4) {
            ForEach(rows, id: \.label) { row in
                GridRow {
                    Text(verbatim: row.label)
                        .foregroundStyle(tokens(.muted))
                        .frame(width: Self.labelWidth, alignment: .leading)
                    Text(verbatim: row.value)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }
}
