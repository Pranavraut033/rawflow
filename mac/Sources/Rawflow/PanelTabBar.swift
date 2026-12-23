// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit column's tabs: the kit's sliding underline over a 1 px divider. Layout and input only; the tabs are
// `PanelTab`'s. It is where Tab enters the right panel: ← and → change the tab, ↓ goes to the first control.
import RawflowKit
import SwiftUI

struct PanelTabBar: View {
    @Binding var selection: PanelTab
    let tokens: Tokens
    let focus: FocusState<FocusStop?>.Binding

    var body: some View {
        SlidingTabs(items: PanelTab.allCases, selection: $selection, tokens: tokens, help: Self.tip) { $0.title }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.bottom, 1)
            .overlay(alignment: .bottom) { Rectangle().fill(tokens(.line)).frame(height: 1) }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Panel tab")
            .rowFocus(focus, equals: .rightPanel, tokens: tokens)
            .onPanelKey { key in
                guard case .step(let by) = key, abs(by) == 1 else { return false }
                let tabs = PanelTab.allCases
                let next = (tabs.firstIndex(of: selection) ?? 0) + Int(by)
                if tabs.indices.contains(next) { selection = tabs[next] }
                return true
            }
    }

    private static func tip(_ tab: PanelTab) -> String {
        switch tab {
        case .look: "Look presets and strength"
        case .fineTune: "Fine-tune adjustments and curve"
        case .details: "File and camera details"
        case .history: "Every step of this photo's edit; click one to go back to it"
        }
    }
}
