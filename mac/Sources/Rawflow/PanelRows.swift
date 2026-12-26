// SPDX-License-Identifier: GPL-3.0-or-later
// The rows of the Fine-tune panel: control rows, sliders, Strength and the Suggested group.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.PanelControl
import SwiftUI

/// The Look's Strength slider, off while no preset is set; its own view, so the document read stays out of `PanelView`.
struct StrengthRow: View {
    let model: EditModel
    let control: PanelControl
    let tokens: Tokens

    var body: some View {
        SliderRow(model: model, control: control, tokens: tokens, value: model.value(control), percent: true)
            .equatable()
            .disabled(DocPath.get(model.doc, "preset") == nil)
    }
}

/// Top-of-Fine-tune "Suggested" group: the 4 controls most used on this trip (or device-wide fallback),
/// reusing the standard panel control rows.
struct SuggestedSectionView: View {
    @Bindable var model: EditModel
    let controls: [PanelControl]
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Disclosure(title: "Suggested", open: model.open("suggested"), tokens: tokens).panelStop(nil)
            if model.openSections.contains("suggested") {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(controls) { control in
                        PanelControlRow(
                            model: model, control: control, tokens: tokens, scrollId: "suggested.\(control.id)")
                    }
                }
                .padding(.bottom, Scale.Space.s)
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .environment(\.panelSection, "suggested")
    }
}

/// One standard control row shared by `SectionView` and `SuggestedSectionView`.
struct PanelControlRow: View {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    var scrollId: String? = nil

    /// Nothing is written while a photo opens: the document is still the last one's.
    private func write(_ change: () -> Void) { if model.disabled == nil { change() } }

    private var isSlider: Bool { if case .slider = control.kind { true } else { false } }
    /// Its sliders each have a menu of their own, and its heading resets all of them.
    private var hasSliders: Bool {
        switch control.kind {
        case .hsl, .splitTone: true
        default: false
        }
    }

    var body: some View {
        // "?" on top-level rows with fields; HSL and split children have none.
        HelpColumn(model: model, control: control.fields.isEmpty ? nil : control, tokens: tokens, inline: isSlider) { rowBody }
            .id(scrollId ?? control.id)
            .contextMenu {
                if !control.fields.isEmpty, !hasSliders { Button("Reset") { write { model.reset(control) } } }
                if model.canPin(control.id) {
                    if model.isFront(control.id) {
                        Button("Unpin") { model.panelChange(.unpin, control.id) }
                    } else {
                        Button("Pin") { model.panelChange(.pin, control.id) }
                    }
                }
            }
    }

    @ViewBuilder private var rowBody: some View {
        switch control.kind {
        case _ where model.missing(control):
            Text(verbatim: "\(control.label) is not available: its subject model is not installed.")
                .font(.scale(.caption))
                .foregroundStyle(tokens(.muted))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, Scale.Space.xs)
        case .slider:
            SliderRow(
                model: model, control: control, tokens: tokens, value: model.value(control), explain: !control.fields.isEmpty,
                fine: model.fineRead(control))
                .equatable()
        case .switch(let d):
            let own = DocPath.get(model.doc, control.id).flatMap { if case .bool(let b) = $0 { b } else { nil } }
            let on = model.switchShown(control) ?? own ?? d
            let locked = model.switchLocked(control)
            PanelRow(
                control: control, tokens: tokens, wide: true, locked: locked, changed: (own ?? d) != d,
                reset: { write { model.reset(control) } }
            ) {
                Toggle(isOn: Binding(get: { on }, set: { next in write { model.setToggle(control, next) } })) {
                    Text(verbatim: control.label)
                }
                .labelsHidden()
                .toggleStyle(.switch)
                .controlSize(.mini)
                .frame(width: PanelGrid.value, alignment: .trailing)
            }
            .disabled(locked)
            .panelStop(control.id, ring: tokens)
            .onPanelKey { key in
                switch key {
                case .step(let by) where abs(by) == 1: write { if on != (by > 0) { model.setToggle(control, by > 0) } }
                case .enter: write { model.setToggle(control, !on) }
                case .reset: write { model.reset(control) }
                default: return false
                }
                return true
            }
        case .choice(let d, let options):
            let chosen = DocPath.get(model.doc, control.id)?.string ?? d
            PanelRow(
                control: control, tokens: tokens, changed: chosen != d, reset: { write { model.reset(control) } }
            ) {
                Picker(selection: Binding(get: { chosen }, set: { next in write { model.setChoice(control, next) } })) {
                    ForEach(options, id: \.value) { Text(verbatim: $0.label).tag($0.value) }
                } label: {
                    Text(verbatim: control.label)
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .panelStop(control.id, ring: tokens)
            .onPanelKey { key in
                switch key {
                case .step(let by) where abs(by) == 1:
                    let next = (options.firstIndex { $0.value == chosen } ?? 0) + Int(by)
                    if options.indices.contains(next) { write { model.setChoice(control, options[next].value) } }
                case .reset: write { model.reset(control) }
                default: return false
                }
                return true
            }
        case .hsl(let tabs): HslRow(model: model, control: control, tabs: tabs, tokens: tokens)
        case .splitTone(let controls): SplitToneRow(model: model, control: control, controls: controls, tokens: tokens)
        case .wbPicker: WbPickerRow(model: model, control: control, tokens: tokens)
        case .curve: CurveRow(model: model, control: control, tokens: tokens)
        // Auto is in the section's header, geometry in the crop tool, Retouch in its own (`SectionView.isHiddenInPanel`).
        case .auto, .rotate, .crop, .retouch: EmptyView()
        }
    }
}

/// A row beside the panel's last column. In learning mode the column is kept on every row, with or without a "?", so the
/// sliders line up.
struct HelpColumn<Row: View>: View {
    let model: EditModel
    let control: PanelControl?
    let tokens: Tokens
    /// A slider has its "?" beside its name and runs the whole width: no column.
    var inline = false
    @ViewBuilder let row: Row
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(alignment: .top, spacing: Scale.Space.xs) {
            row.frame(maxWidth: .infinity, alignment: .leading)
            if model.learningMode, !inline {
                ZStack {
                    Color.clear
                    if let control { ExplainButton(model: model, control: control, tokens: tokens) }
                }
                .frame(width: PanelGrid.help, height: PanelGrid.rowHeight)
                .transition(policy.fade)
            }
        }
        .motion(model.learningMode ? .standard : .exit, value: model.learningMode)
    }
}

/// The grid of a row (`PanelGrid`): label, what the control draws up to the end of the value column, reset. The reset
/// column is always there: a reset button once the photo has its own value, a lock while the preset holds the control.
private struct PanelRow<Content: View>: View {
    let control: PanelControl
    let tokens: Tokens
    /// The label takes the space of a slider too: a switch has none.
    var wide = false
    /// Two lines: the label and reset, then the content across the row (sliders).
    var stacked = false
    var locked = false
    let changed: Bool
    let reset: () -> Void
    /// A double-click on the label; nil is `reset`.
    var glide: (() -> Void)?
    /// Stacked rows: what follows the name ("?"), and what sits at the right of the title line (value, step arrows).
    var beside: AnyView?
    var trailing: AnyView?
    @ViewBuilder let content: Content

    var body: some View {
        if stacked {
            // A slider: its name, "?", value and reset on one line, then the slider across the whole row, so a small
            // move of the knob is a small change.
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: Scale.Space.xs) {
                    label
                    beside
                    Spacer(minLength: 0)
                    trailing
                    resetSlot
                }
                .frame(height: Self.titleHeight)
                HStack(spacing: Scale.Space.xs) { content }.frame(height: PanelGrid.rowHeight)
            }
        } else {
            HStack(spacing: Scale.Space.xs) {
                label
                    .frame(maxWidth: wide ? .infinity : PanelGrid.label, alignment: .leading)
                    .frame(width: wide ? nil : PanelGrid.label)
                content
                resetSlot
            }
            .frame(height: PanelGrid.rowHeight)
        }
    }

    private static var titleHeight: CGFloat { PanelGrid.rowHeight }

    /// The short name where there is one; VoiceOver and the tooltip have the full one.
    private var label: some View {
        Text(verbatim: control.short ?? control.label)
            .accessibilityLabel(Text(verbatim: control.label))
            .lineLimit(1)
            .truncationMode(.tail)
            .foregroundStyle(tokens(.muted))
            .contentShape(.rect)
            .onTapGesture(count: 2) { (glide ?? reset)() }
            .help(Text(verbatim: control.label + (control.fields.isEmpty ? "" : " · double-click to reset")))
    }

    private var resetSlot: some View {
        ZStack {
            Color.clear
            if locked {
                Image(systemName: "lock.fill").font(.scale(.caption)).foregroundStyle(tokens(.muted))
                    .help("From the preset")
                    .accessibilityLabel("From the preset")
            } else if changed, !control.fields.isEmpty {
                Button("Reset", systemImage: "arrow.counterclockwise", action: reset)
                    .font(.scale(.caption))
                    .kitButton(.icon(), tokens)
                    .accessibilityLabel(Text(verbatim: "Reset \(control.label)"))
                    .help("Reset")
            }
        }
        .frame(width: PanelGrid.reset)
    }
}

/// A slider in the panel's grid, with its value as text (S14 §2.13 item 6, S10 §2.2). Its keys are `PanelKey`'s: arrows
/// step, committing 600 ms after the last; Return types a value; Backspace, 0 or a double-click resets. The value is also
/// a button that opens the field, which commits on Return and reverts on Esc or when focus leaves.
struct SliderRow: View, Equatable {
    @Bindable var model: EditModel
    let control: PanelControl
    let tokens: Tokens
    /// The document's value, read by the parent, so this row does not depend on the whole document.
    let value: Double
    /// The value is shown as a percent of 1 ("100 %"), for Strength.
    var percent = false
    /// Learning mode shows a "?" beside the name.
    var explain = false
    /// A fine-tune field's total text, tick, spoken value and lock, read by the parent; nil for any other slider.
    var fine: EditModel.FineRead? = nil
    @State private var typing = false
    @State private var typed = ""
    /// Counts double-click resets: the knob glides back for those, and for nothing else.
    @State private var resets = 0
    @FocusState private var fieldFocused: Bool
    @Environment(\.panelFocus) private var focus
    @Environment(\.panelSection) private var section

    nonisolated static func == (a: SliderRow, b: SliderRow) -> Bool {
        // The theme too: a switch of theme, or the palette arriving at start-up, must redraw the row.
        a.control == b.control && a.value == b.value && a.percent == b.percent && a.fine == b.fine && a.explain == b.explain
            && a.tokens.variant == b.tokens.variant && (a.tokens.palette == nil) == (b.tokens.palette == nil)
    }

    /// Nothing is written while a photo opens: the document is still the last one's.
    private func write(_ change: () -> Void) { if model.disabled == nil { change() } }

    private func glideBack() {
        write {
            resets += 1
            model.reset(control)
        }
    }

    private func type(_ text: String) {
        typed = text
        typing = true
    }

    /// One of the two small arrows beside the value: one step a click (⇧ ten, ⌥ a tenth), repeating while held. The
    /// slider itself is what VoiceOver adjusts, so the arrows are hidden from it.
    private func stepArrow(_ symbol: String, _ direction: Double) -> some View {
        Button {
            let keys = NSEvent.modifierFlags
            let size = keys.contains(.shift) ? 10 : keys.contains(.option) ? 0.1 : 1
            write { model.nudge(control, steps: direction * size) }
        } label: {
            Image(systemName: symbol).font(.scale(.caption)).imageScale(.small).fontWeight(.semibold)
                .foregroundStyle(tokens(.muted))
                .frame(width: PanelGrid.reset, height: PanelGrid.rowHeight / 2)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .buttonRepeatBehavior(.enabled)
        .help(Text(verbatim: "One step \(direction > 0 ? "up" : "down") · ⇧ ten steps · ⌥ a tenth"))
        .accessibilityHidden(true)
    }

    /// Return and Esc give the focus back to the slider.
    private func stopTyping() {
        typing = false
        focus?.wrappedValue = PanelStop(section: section, control: control.id)
    }

    @ViewBuilder private func valueAndArrows(text: String, full: String, differs: Bool) -> some View {
            Group {
                if typing {
                    TextField(text: $typed) { Text(verbatim: control.label) }
                        .labelsHidden()
                        .textFieldStyle(.plain)
                        .multilineTextAlignment(.trailing)
                        .focused($fieldFocused)
                        .onAppear { fieldFocused = true }
                        .onSubmit {
                            if let number = SliderText.number(typed) {
                                write { model.enter(control, percent ? number / 100 : number) }
                            }
                            stopTyping()
                        }
                        .onExitCommand { stopTyping() }
                        .onDisappear { model.fieldEditing = false }
                        .onChange(of: fieldFocused) { _, focused in
                            if !focused { typing = false }
                        }
                        .frame(width: PanelGrid.value, height: UIPolicy.minimumTarget)
                        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
                } else {
                    Button { type(full) } label: {
                        Text(verbatim: text).lineLimit(1)
                            .foregroundStyle(tokens(differs ? .text : .muted))
                            .frame(width: PanelGrid.value, height: UIPolicy.minimumTarget, alignment: .trailing)
                    }
                    .ringButton(tokens)
                    .accessibilityLabel(Text(verbatim: "Type a value for \(control.label)"))
                }
            }
            .monospacedDigit()
            VStack(spacing: 0) {
                stepArrow("chevron.up", 1)
                stepArrow("chevron.down", -1)
            }
    }

    var body: some View {
        if case .slider(let d, let hi, let lo, let step) = control.kind {
            // Strength is 0 to 1.5 in the document, and read and typed in percent.
            let (total, shownStep) = percent ? (value * 100, 1) : (fine?.total ?? value, step)
            let text = SliderText.format(total, step: shownStep) + (percent ? " %" : "")
            let full = SliderText.full(total, step: shownStep)
            let locked = fine?.locked == true
            let differs = fine.map { $0.own.map { abs($0) > 1e-9 } ?? false } ?? (abs(value - (d ?? 0)) > 1e-9)
            PanelRow(
                control: control, tokens: tokens, stacked: true, locked: locked, changed: differs,
                reset: { write { model.reset(control) } }, glide: glideBack,
                beside: explain && model.learningMode
                    ? AnyView(ExplainButton(model: model, control: control, tokens: tokens)) : nil,
                trailing: AnyView(valueAndArrows(text: text, full: full, differs: differs))
            ) {
                KitSlider(
                    value: value, range: lo...hi, label: control.label, origin: lo < 0 ? d : nil, tick: fine?.tick,
                    colours: control.track.map(Tokens.track), tokens: tokens,
                    set: { next in
                        write { model.change(control, to: next, fine: NSEvent.modifierFlags.contains(.option)) }
                    },
                    onEditingChanged: model.gesture
                )
                .motion(.move, value: resets)
                .accessibilityValue(Text(verbatim: fine?.a11y ?? text))
                // VoiceOver's own increment is not the panel step: adjust by one step.
                .accessibilityAdjustableAction { dir in
                    write { model.nudge(control, steps: dir == .increment ? 1 : -1) }
                }
                .simultaneousGesture(TapGesture(count: 2).onEnded { glideBack() })
                .panelStop(control.id)
                .onPanelKey { key in
                    switch key {
                    case .step(let steps): write { model.nudge(control, steps: steps) }
                    case .enter: type(full)
                    case .reset: write { model.reset(control) }
                    default: return false
                    }
                    return true
                }
            }
            .disabled(locked)
            .onChange(of: typing) { _, now in model.fieldEditing = now }
        }
    }
}
