// SPDX-License-Identifier: GPL-3.0-or-later
// The right panel of the Edit view: its tabs, keys and Fine-tune list.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Panel
import SwiftUI

extension View {
    /// One fold of the right panel: the inset every row shares. Its header draws the line.
    func panelFold(_ tokens: Tokens) -> some View { padding(.horizontal, PanelView.rowPadding) }
}

struct PanelView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    /// The Edit view's focus: the tabs are the right panel's entry stop.
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @FocusState private var at: PanelStop?
    /// Where the focus goes once its section, just opened, is on screen.
    @State private var landing: PanelStop?

    /// The rows' text size: the wireframe's 12 px body (design/wireframes/v2-edit-compact.html).
    static let fontSize = Scale.Text.label.rawValue
    static let valueWidth = PanelGrid.value
    static let rowPadding = Scale.Space.m
    /// Tauri's 288 px column (`Edit.tsx`).
    static let width: CGFloat = 288
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        ScrollViewReader { scroller in
            VStack(alignment: .leading, spacing: 0) {
                // Not off with the controls: the tab can be switched while a photo loads. It is the panel's entry stop.
                PanelTabBar(selection: $model.panelTab, tokens: tokens, focus: focus)
                    .padding(.horizontal, Self.rowPadding)
                    .padding(.vertical, Scale.Space.xs)
                if let off = model.offReason { offLine(off) }
                ScrollView { content }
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
                    if model.current != nil { CloseUpsFold(model: model, tokens: tokens) }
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
            model.panelTab = PanelTab.allCases[i]
            focus.wrappedValue = .rightPanel
        case .region:
            // With Full Keyboard Access, AppKit's own loop reaches what the arrows do not: cards and fields in Look and
            // Details, and in Fine-tune the buttons, menu and folds. There the tab bar still goes to the next region.
            if NSApp.isFullKeyboardAccessEnabled, model.panelTab != .fineTune || focus.wrappedValue != .rightPanel {
                return .ignored
            }
            return tab(press, .rightPanel)
        case .step, .enter, .reset, nil: return .ignored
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

    // MARK: Fine-tune tab: the info lines, histogram, the sections

    private var fineTune: some View {
        VStack(alignment: .leading, spacing: 0) {
            PresetInfo(model: model, tokens: tokens)
            HistogramBox(model: model, tokens: tokens)
                .frame(height: 72)
                .padding(.horizontal, Self.rowPadding)
                .padding(.vertical, Scale.Space.s)
            InfoLines(model: model, tokens: tokens)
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
        .padding(.vertical, Scale.Space.s)
        .motion(model.panelNotice == nil ? .exit : .standard, value: model.panelNotice)
        .motion(.standard, value: model.suggestedControls.isEmpty)
    }

    private var sections: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let panel = model.panel {
                adjustments(panel)
                if let notice = model.panelNotice { noticeRow(notice).transition(policy.fade) }
                let suggested = model.suggestedControls
                if !suggested.isEmpty {
                    SuggestedSectionView(model: model, controls: suggested, tokens: tokens).transition(policy.fade)
                }
                ForEach(panel.sections.filter { SectionView.hasVisibleControls($0) }) { section in
                    SectionView(model: model, section: section, tokens: tokens)
                }
            }
        }
    }

    // MARK: The adaptive panel's header (Tauri `Panel.tsx`): "Adjustments" and the panel menu

    private func adjustments(_ panel: Panel) -> some View {
        HStack {
            Text("Adjustments").font(.scale(.heading)).foregroundStyle(tokens(.text)).accessibilityAddTraits(.isHeader)
            Spacer()
            Menu {
                Toggle(
                    "Learning mode",
                    isOn: Binding(get: { model.learningMode }, set: { model.setLearningMode($0) }))
                Button("Show everything") { model.panelChange(.showEverything) }
                Button("Reset layout") { model.panelChange(.resetLayout) }
                Menu("Customise") {
                    ForEach(panel.sections.filter { SectionView.hasVisibleControls($0) }) { section in
                        Section(section.label) {
                            ForEach(section.controls.filter { !SectionView.isHiddenInPanel($0) }) { control in
                                Toggle(
                                    isOn: Binding(
                                        get: { model.isFront(control.id) },
                                        set: { model.panelChange($0 ? .pin : .unpin, control.id) })
                                ) { Text(verbatim: control.label) }
                            }
                        }
                    }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .frame(width: UIPolicy.minimumTarget, height: UIPolicy.minimumTarget)
                    .contentShape(.rect)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .hoverRow(tokens)
            .pointerStyle(.link)
            .help("Panel menu")
            .accessibilityLabel("Panel menu")
        }
        .padding(.horizontal, Self.rowPadding)
        .padding(.vertical, Scale.Space.xs)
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
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.updatesFrequently)
    }
}
