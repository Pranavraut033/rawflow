// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit column's tabs as tabs, not a row of buttons: plain text, the open one in the primary colour with a 2 pt
// accent underline, the others muted, and a 1 px divider under the row. Layout and input only; the tabs are
// `PanelTab`'s.
import RawflowKit
import SwiftUI

struct PanelTabBar: View {
    @Binding var selection: PanelTab
    let tokens: Tokens

    var body: some View {
        HStack(spacing: 16) {
            ForEach(PanelTab.allCases, id: \.self) { tab in
                let on = tab == selection
        Button { selection = tab } label: {
            Text(verbatim: tab.title)
                .fontWeight(on ? .semibold : .regular)
                .foregroundStyle(on ? tokens(.text) : tokens(.muted))
                .padding(.vertical, 5)
                .overlay(alignment: .bottom) {
                    Rectangle().fill(on ? tokens(.accent) : .clear).frame(height: 2)
                }
                .contentShape(.rect)
        }
        .ringButton(tokens)
        .accessibilityAddTraits(on ? .isSelected : [])
        .help(Self.tip(tab))
            }
            Spacer(minLength: 0)
        }
        .padding(.bottom, 1)
        .overlay(alignment: .bottom) { Rectangle().fill(tokens(.line)).frame(height: 1) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Panel tab")
    }

    private static func tip(_ tab: PanelTab) -> String {
        switch tab {
        case .look: "Look presets and strength"
        case .fineTune: "Fine-tune adjustments and curve"
        case .details: "File and camera details"
        }
    }
}
