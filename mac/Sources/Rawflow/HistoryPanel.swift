// SPDX-License-Identifier: GPL-3.0-or-later
// The History tab of the right panel.
import RawflowKit
import SwiftUI

/// The History tab: every step of the open photo's edit, newest first as the core lists it. A click goes back to one.
struct HistoryList: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSubheader(title: "Steps, newest first", tokens: tokens)
            rows
                .loading(model.opening && model.history.isEmpty, label: "Reading the history…") {
                    SkeletonRow(tokens: tokens)
                }
        }
        .padding(PanelView.rowPadding)
        .environment(\.panelSection, "history")
    }

    private var rows: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let error = model.historyError {
                HStack {
                    NoticeLine(.error, error, tokens)
                    Button("Try again") { Task { await model.rereadPhoto() } }.kitButton(.link, tokens)
                }
            } else if model.history.isEmpty {
                Text("No edits yet. Each change you make is listed here, and a click goes back to it.")
                    .foregroundStyle(tokens(.muted)).fixedSize(horizontal: false, vertical: true)
                    .frame(minHeight: UIPolicy.minimumTarget)
            }
            ForEach(model.history, id: \.entry.seq) { row in
                Button {
                    model.restore(row.entry.seq)
                } label: {
                    HStack(spacing: Scale.Space.s) {
                        Image(systemName: row.entry.isCursor ? "circle.fill" : "circle")
                            .font(.scale(.caption)).imageScale(.small).foregroundStyle(tokens(.muted))
                        Text(verbatim: row.label).lineLimit(1)
                    }
                }
                .kitButton(.row(), tokens)
                .help("Go back to this step")
                .accessibilityLabel(Text(verbatim: row.label + (row.entry.isCursor ? ", current" : "")))
                .panelStop(String(row.entry.seq), ring: tokens)
                .onPanelKey {
                    if $0 == .enter { model.restore(row.entry.seq) }
                    return $0 == .enter
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
