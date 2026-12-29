// SPDX-License-Identifier: GPL-3.0-or-later
// The right panel of the Edit view: its title, keys and Fine-tune list.
import AppKit
import RawflowKit
import SwiftUI

extension View {
    /// One fold of the right panel: the inset every row shares. Its header draws the line.
    func panelFold(_ tokens: Tokens) -> some View { padding(.horizontal, PanelView.rowPadding) }

    /// The top of a tab that does not scroll, with a line under it.
    func pinnedTop(_ tokens: Tokens) -> some View {
        padding(.horizontal, PanelView.rowPadding)
            .padding(.vertical, Scale.Space.xs)
            // One point down, over the line of the first heading: a single line at rest and while the rows scroll under it.
            .overlay(alignment: .bottom) { Rectangle().fill(tokens(.line)).frame(height: 1).offset(y: 1) }
            .zIndex(1)
    }
}

struct PanelView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    /// The Edit view's focus: the title is the right panel's entry stop.
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @FocusState private var at: PanelStop?
    /// Where the focus goes once its section, just opened, is on screen.
    @State private var landing: PanelStop?
    /// The pointer is over the rows: what comes and goes above them waits.
    @State private var pointed = false

    /// The rows' text size: the wireframe's 12 px body (design/wireframes/v2-edit-compact.html).
    static let fontSize = Scale.Text.label.rawValue
    static let rowPadding = Scale.Space.m
    /// Tauri's 288 px column (`Edit.tsx`).
    static let width: CGFloat = 288
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        ScrollViewReader { scroller in
            VStack(alignment: .leading, spacing: 0) {
                // Where Tab enters the panel; ↓ goes to the first control.
                PanelTitle(title: EditTool(model.panelTab).title, tokens: tokens) { PanelActions(model: model, tokens: tokens) }
                    .rowFocus(focus, equals: .rightPanel, tokens: tokens)
                if let off = model.offReason { offLine(off) }
                if model.current != nil {
                    if model.panelTab != .fineTune, let list = model.autoShown {
                        AutoResults(model: model, list: list, tokens: tokens).pinnedTop(tokens)
                    }
                    if model.panelTab == .look { PinnedLook(model: model, tokens: tokens) }
                    if model.panelTab == .fineTune { PinnedHistogram(model: model, tokens: tokens) }
                }
                ScrollView { content }
                    .onHover { pointed = $0 }
                    .task(id: model.reveal) {  // "Go to": the sections open first (`SectionView`), then the row is brought in
                        guard let id = model.reveal else { return }
                        try? await Task.sleep(for: .milliseconds(150))
                        policy.withMotion(.move) { scroller.scrollTo(id, anchor: .center) }
                        model.reveal = nil
                    }
                    .clipped()
            }
            .environment(\.panelFocus, $at)
            .onKeyPress { key($0, scroller) }
            .onChange(of: model.openSections) {
                guard let stop = landing else { return }
                landing = nil
                stand(on: stop, scroller)
            }
        }
        .font(.scale(.label))
    }

    @ViewBuilder private var content: some View {
        VStack(alignment: .leading, spacing: 0) {
            if model.current == nil && model.panelTab != .look {
                StateCard(
                    tokens: tokens, icon: "photo", title: "No photo open",
                    message: model.panelTab == .details
                        ? "Choose a photo to see its details."
                        : model.panelTab == .history ? "Choose a photo to see its steps." : "Choose a photo to adjust it.")
            } else {
                if model.panelTab == .look || model.panelTab == .fineTune {
                    PhotoNotesFold(model: model, tokens: tokens)
                }
                switch model.panelTab {
                case .look: LookPanel(model: model, tokens: tokens)
                case .fineTune: fineTune
                case .details: DetailsPanel(model: model, tokens: tokens)
                case .history: HistoryList(model: model, tokens: tokens).disabled(model.controlsOff)
                }
            }
        }
    }

    // MARK: Keys

    /// The keys that move the focus or the tab. SwiftUI asks an ancestor before the focused view, so what a control does
    /// itself is left to it here.
    private func key(_ press: KeyPress, _ scroller: ScrollViewProxy) -> KeyPress.Result {
        // A text field in the panel (a value, the preset search, the details filter) keeps every key.
        if model.fieldEditing || NSApp.keyWindow?.firstResponder is NSText { return .ignored }
        // A point of the tone curve moves with every arrow, and has its own Tab and Esc.
        let onPoint = at == nil && model.curveFocus != nil
        switch PanelKey(KeyCombo(press)) {
        case .control where onPoint, .region where onPoint, .leave where onPoint: return .ignored
        case .control(let by):
            if let next = PanelStops.control(from: at, by: by, in: model.panelStops) {
                stand(on: next, scroller)
            } else if by < 0 {
                focus.wrappedValue = .rightPanel
            }
        case .section(let by):
            if let next = PanelStops.header(from: at, by: by, in: model.panelStops) { stand(on: next, scroller) }
        case .leave: focus.wrappedValue = .photo
        case .tab(let i):
            model.openTool(EditTool.allCases[i])
            focus.wrappedValue = .rightPanel
        case .region:
            // With Full Keyboard Access, AppKit's own loop reaches what the arrows do not: cards and fields in Look and
            // Details, and in Fine-tune the buttons, menu and folds. There the title still goes to the next region.
            if NSApp.isFullKeyboardAccessEnabled, model.panelTab != .fineTune || focus.wrappedValue != .rightPanel {
                return .ignored
            }
            return tab(press, .rightPanel)
        case .step, .enter, .reset, .name, nil: return .ignored
        }
        return .handled
    }

    /// Focuses a stop and brings it in sight, at once; a control in a closed section after the section has opened.
    private func stand(on stop: PanelStop, _ scroller: ScrollViewProxy) {
        if stop.control != nil, !model.openSections.contains(stop.section) {
            landing = stop
            model.openSections.insert(stop.section)
        } else {
            at = stop
            scroller.scrollTo(stop)
        }
    }

    /// Why the controls stay off, with the way out when there is one.
    private func offLine(_ reason: String) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            NoticeLine(.warning, reason, tokens).fixedSize(horizontal: false, vertical: true)
            if model.stored == .unreadable, model.canReset {
                Button("Reset this photo") { model.resetAll() }.kitButton(.secondary, tokens)
            }
        }
        .padding(.horizontal, Self.rowPadding)
        .padding(.vertical, Scale.Space.s)
    }

    // MARK: Fine-tune tab: the panel's notice, the sections. The histogram over them does not scroll (`PinnedHistogram`).

    private var fineTune: some View {
        VStack(alignment: .leading, spacing: 0) {
            sections
                .loading(model.panel == nil, label: "Reading the controls…") {
                    VStack(spacing: Scale.Space.xs) {
                        ForEach(0..<12, id: \.self) { _ in SkeletonRow(tokens: tokens) }
                    }
                    .padding(.horizontal, Self.rowPadding)
                }
                // A photo that opens fast does not grey the panel. Until it is open the rows take no click here, and
                // `PanelControlRow` and `SliderRow` refuse the keys.
                .allowsHitTesting(!model.opening)
                .disabled(model.controlsOff)
        }
        .padding(.bottom, Scale.Space.s)
        .motion(model.panelNotice == nil ? .exit : .standard, value: model.panelNotice)
    }

    private var sections: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let panel = model.panel {
                if let notice = model.panelNotice { noticeRow(notice).transition(policy.fade) }
                PreferOffer(model: model, pointed: pointed, tokens: tokens)
                ForEach(panel.sections.filter { SectionView.hasVisibleControls($0) }) { section in
                    SectionView(model: model, section: section, tokens: tokens)
                }
            }
        }
    }

    /// The promotion or bulk-change notice, with Undo and Close (S10-A26, A28).
    private func noticeRow(_ notice: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Scale.Space.xs) {
            NoticeLine(.info, notice, tokens).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            Button("Undo") { model.panelChange(.undo) }.kitButton(.link, tokens)
            Button("Close", systemImage: "xmark") { model.panelNotice = nil }.kitButton(.icon(), tokens).help("Close")
        }
        .padding(.leading, Scale.Space.s)
        .padding(.vertical, Scale.Space.xs)
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)).allowsHitTesting(false) }
        .padding(.horizontal, Self.rowPadding)
        .padding(.bottom, Scale.Space.xs)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.updatesFrequently)
    }
}
