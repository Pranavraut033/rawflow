// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit column's tabs: the kit's sliding underline over a 1 px divider. Layout and input only; the tabs are
// `PanelTab`'s.
import RawflowKit
import SwiftUI

struct PanelTabBar: View {
    @Binding var selection: PanelTab
    let tokens: Tokens

    var body: some View {
        SlidingTabs(items: PanelTab.allCases, selection: $selection, tokens: tokens, help: Self.tip) { $0.title }
            .frame(maxWidth: .infinity, alignment: .leading)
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
