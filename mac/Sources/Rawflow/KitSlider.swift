// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's slider (`design/BRAND.md`): a thin track in the theme's accent, filled from the control's own origin, with
// the preset's tick inside it. Its arithmetic is `RawflowKit/SliderMath.swift`.
import AppKit
import RawflowKit
import SwiftUI

/// A slider at `value`. A drag tracks the pointer with no animation, and with Option held moves a tenth as far. The
/// knob follows the pointer while the caller may snap what `set` hands it.
///
/// It handles no keys and no double-click: attach `.onKeyPress`, `.accessibilityValue` and
/// `.accessibilityAdjustableAction` to it. It draws its own focus ring, so do not wrap it in `Ringed`.
/// `Animatable`, so a reset glides inside `.motion(.move, value: resets)` and every other change is at once.
struct KitSlider: View, Animatable {
    var value: Double
    let range: ClosedRange<Double>
    let label: String
    /// Where the fill starts: the default value on a ± slider. Nil fills from the low end.
    var origin: Double?
    /// The preset's value, marked inside the track.
    var tick: Double?
    let tokens: Tokens
    let set: (Double) -> Void
    /// True when a drag begins, false when it ends, also when the slider goes away under it.
    var onEditingChanged: (Bool) -> Void = { _ in }

    @State private var drag: SliderDrag?
    @State private var hovered = false
    /// Resets by itself when a drag is cancelled, which `onEnded` does not report.
    @GestureState private var pressing = false
    @FocusState private var focused: Bool
    @Environment(\.isEnabled) private var enabled

    private static let thickness = Scale.Space.xs

    nonisolated var animatableData: Double {
        get { value }
        set { value = newValue }
    }

    var body: some View {
        GeometryReader { geo in
            let track = SliderTrack(range: range, width: geo.size.width)
            let shown = drag?.value ?? value
            ZStack(alignment: .leading) {
                bar(track, shown: shown)
                knob.offset(x: track.x(of: shown) - SliderTrack.knob / 2)
            }
            .frame(maxHeight: .infinity)
            .contentShape(.rect)
            .gesture(dragging(on: track))
        }
        .frame(minWidth: 40)
        .frame(height: UIPolicy.minimumTarget)
        .opacity(enabled ? 1 : 0.4)
        .hovering($hovered)
        .accessibilityRepresentation {
            Slider(value: Binding(get: { value }, set: { set($0) }), in: range) { Text(verbatim: label) }
        }
        .focusable()
        .focused($focused)
        .focusEffectDisabled()
        .overlay { FocusRingShape(on: focused, tokens: tokens) }
        .onChange(of: pressing) { _, down in if !down { end() } }
        // A slider removed mid-drag (photo switch, fold closed) never sends the end of its gesture.
        .onDisappear { end() }
    }

    private func bar(_ track: SliderTrack, shown: Double) -> some View {
        let fill = track.fill(from: origin ?? range.lowerBound, to: shown)
        return ZStack(alignment: .leading) {
            Rectangle().fill(tokens(.muted).opacity(0.4))
            Rectangle().fill(tokens(.accent)).frame(width: fill.upperBound - fill.lowerBound).offset(x: fill.lowerBound)
            if let tick {
                Rectangle().fill(tokens(.text)).frame(width: 2).offset(x: track.x(of: tick) - 1)
            }
        }
        .frame(height: Self.thickness)
        .clipShape(.capsule)
    }

    /// Hover and press show as a halo: the knob itself keeps its size, so its place stays readable.
    private var knob: some View {
        Circle().fill(tokens(.text))
            .overlay { Circle().strokeBorder(tokens(.surface)) }
            .frame(width: SliderTrack.knob, height: SliderTrack.knob)
            .background {
                Circle().fill(halo)
                    .padding(-Scale.Space.xs)
                    .motion(.fast, value: hovered)
                    .motion(.fast, value: drag == nil)
            }
    }

    private var halo: Color {
        if !enabled { return .clear }
        return drag != nil ? tokens(.accent).opacity(0.35) : tokens(.text).opacity(hovered ? 0.16 : 0)
    }

    private func dragging(on track: SliderTrack) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .updating($pressing) { _, down, _ in down = true }
            .onChanged { move in
                let fine = NSEvent.modifierFlags.contains(.option)
                let before = drag?.value ?? value
                var next = drag ?? SliderDrag(at: move.startLocation.x, value: value, fine: fine, on: track)
                next.move(to: move.location.x, fine: fine, on: track)
                if drag == nil {
                    focused = true
                    onEditingChanged(true)
                }
                drag = next
                if next.value != before { set(next.value) }
            }
            .onEnded { _ in end() }
    }

    private func end() {
        guard drag != nil else { return }
        drag = nil
        onEditingChanged(false)
    }
}
