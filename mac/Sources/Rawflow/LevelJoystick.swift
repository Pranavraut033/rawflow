// SPDX-License-Identifier: GPL-3.0-or-later
// The Level flyout's control: a horizontal joystick for `geometry.straighten`. Dragging the knob off the centre turns
// the photo at a rate that grows with the deflection (fine near the centre, 10°/s at the end) for as long as it is
// held; on release the knob springs back and the value stays, committed once. Layout, drawing and input only: every
// value goes through the panel slider's own path (`EditModel.change`, `gesture`, `nudge`, `type`, `reset`), which
// snaps and clamps to the control's range and step.
import struct RawflowProtocol.PanelControl
import SwiftUI

struct LevelJoystick: View {
    let model: EditModel
    let control: PanelControl
    let tokens: Tokens
    /// The knob's place, -1 (left end) to 1 (right end); 0 when it is not held.
    @State private var deflection = 0.0
    /// The unsnapped value while the knob is held: the document keeps the stepped value, so adding a small turn to
    /// that would never move it.
    @State private var held: Double?
    @State private var pump: Task<Void, Never>?
    @GestureState private var dragging = false
    @State private var typing = false
    @State private var typed = ""
    @FocusState private var fieldFocused: Bool
    @FocusState private var focused: Bool

    /// Degrees per second at full deflection; the rate grows with the square of the deflection.
    private static let fastest = 10.0
    private static let knob: CGFloat = 18

    var body: some View {
        if case .slider(_, let hi, let lo, let step) = control.kind {
            let value = model.value(control)
            let text = EditModel.format(value, step: step)
            HStack(spacing: 8) {
                Text(verbatim: control.short ?? control.label)
                    .foregroundStyle(tokens(.muted))
                    .frame(width: PanelView.labelWidth, alignment: .leading)
                    .contentShape(.rect)
                    .onTapGesture(count: 2) { model.reset(control) }
                GeometryReader { geo in track(width: geo.size.width) }
                    .frame(height: 28)
                    .focusable()
                    .focused($focused)
                    .focusEffectDisabled()
                    .onTapGesture(count: 2) { model.reset(control) }
                    .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .delete]) { press in
                        let by = press.modifiers.contains(.shift) ? 10 : 1
                        switch press.key {
                        case .leftArrow, .downArrow: model.nudge(control, steps: -by)
                        case .rightArrow, .upArrow: model.nudge(control, steps: by)
                        default: model.reset(control)
                        }
                        return .handled
                    }
                    .onDisappear { release() }
                    .accessibilityElement()
                    .accessibilityLabel(Text(verbatim: control.label))
                    .accessibilityValue(Text(verbatim: "\(text) degrees"))
                    .accessibilityAdjustableAction { dir in model.nudge(control, steps: dir == .increment ? 1 : -1) }
                    .help(Text(verbatim: "Drag off the centre to turn, further is faster · arrows 0.1°, ⇧ 1° · double-click resets"))
                if typing {
                    TextField(text: $typed) { Text(verbatim: control.label) }
                        .labelsHidden()
                        .textFieldStyle(.plain)
                        .multilineTextAlignment(.trailing)
                        .monospacedDigit()
                        .focused($fieldFocused)
                        .onAppear { fieldFocused = true }
                        .onSubmit {
                            model.type(control, typed)
                            typing = false
                        }
                        .onExitCommand { typing = false }
                        .onDisappear { model.fieldEditing = false }
                        .onChange(of: fieldFocused) { _, now in
                            if !now { typing = false }
                        }
                        .frame(width: PanelView.valueWidth)
                } else {
                    Button {
                        typed = text
                        typing = true
                    } label: {
                        Text(verbatim: "\(text)°").monospacedDigit()
                            .frame(width: PanelView.valueWidth, alignment: .trailing)
                    }
                    .ringButton(tokens)
                    .accessibilityLabel(Text(verbatim: "Type a value for \(control.label)"))
                }
                Button { model.reset(control) } label: {
                    Image(systemName: "arrow.counterclockwise").frame(width: 24, height: 24).contentShape(.rect)
                }
                .ringButton(tokens, cornerRadius: 6)
                .disabled(value == 0)
                .accessibilityLabel(Text(verbatim: "Reset straighten"))
                .help(Text(verbatim: "Reset straighten"))
            }
            .padding(.vertical, 2)
            .onChange(of: typing) { _, now in model.fieldEditing = now }
            .disabled(hi <= lo)
        }
    }

    /// The groove, the centre mark and the knob; a drag on it turns the photo while it is held.
    private func track(width: CGFloat) -> some View {
        let half = max((width - Self.knob) / 2, 1)
        return ZStack {
            Capsule().fill(tokens(.line)).frame(height: 4)
            Rectangle().fill(tokens(.muted)).frame(width: 1.5, height: 12)
            Circle()
                .fill(held == nil ? tokens(.text) : tokens(.accent))
                .overlay { Circle().strokeBorder(tokens(.line), lineWidth: 1) }
                .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: Self.knob / 2) }
                .frame(width: Self.knob, height: Self.knob)
                .offset(x: deflection * half)
        }
        .frame(width: width, height: 28)
        .contentShape(.rect)
        .gesture(
            // A little distance first, so a click or a double-click opens no gesture (and no empty undo step).
            DragGesture(minimumDistance: 3, coordinateSpace: .local)
                .onChanged { drag in
                    deflection = min(1, max(-1, drag.translation.width / half))
                    grab()
                }
                .updating($dragging) { _, state, _ in state = true }
                .onEnded { _ in release() }
        )
        // A cancelled drag (window loses key, a modal opens) resets `dragging` without `onEnded`; release is idempotent.
        .onChange(of: dragging) { _, now in
            if !now { release() }
        }
    }

    /// The knob is taken: one slider gesture, and a timer turning the photo by the deflection until release.
    private func grab() {
        guard pump == nil else { return }
        held = model.value(control)
        focused = true
        model.gesture(true)
        let clock = ContinuousClock()
        pump = Task {
            var last = clock.now
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(16))
                let now = clock.now
                let span = last.duration(to: now).components
                last = now
                turn(Double(span.seconds) + Double(span.attoseconds) / 1e18)
            }
        }
    }

    /// `seconds` of turning at the knob's deflection, from the unsnapped value; the model snaps and clamps it.
    private func turn(_ seconds: Double) {
        guard case .slider(_, let hi, let lo, _) = control.kind, let value = held else { return }
        let next = min(hi, max(lo, value + Self.fastest * deflection * abs(deflection) * seconds))
        held = next
        model.change(control, to: next)
    }

    /// The knob is let go (or the view leaves): it springs back, the value stays, and the gesture ends once.
    private func release() {
        pump?.cancel()
        pump = nil
        withAnimation(.spring(duration: 0.2)) { deflection = 0 }
        guard held != nil else { return }
        held = nil
        model.gesture(false)
    }
}
