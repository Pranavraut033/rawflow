// SPDX-License-Identifier: GPL-3.0-or-later
// The one way to animate (`design/BRAND.md` principles 1, 3, 5 and 6): `UIPolicy` hands out every animation and
// transition, so Reduce Motion is honoured everywhere. Under it nothing moves or scales; what enters or leaves fades
// in 150 ms. Never use these on the photo canvas, slider tracking, before/after, the histogram or anything a key starts.
import AppKit
import RawflowKit
import SwiftUI

extension EnvironmentValues {
    /// The accessibility policy, from the system's switches. Computed, so sheets and every window have it with
    /// nothing to inject: `@Environment(\.uiPolicy) private var policy`.
    var uiPolicy: UIPolicy {
        UIPolicy(
            settings: AccessibilitySettings(
                reduceMotion: accessibilityReduceMotion, reduceTransparency: accessibilityReduceTransparency),
            announcer: VoiceOverAnnouncer())
    }
}

extension Motion {
    fileprivate var swiftUI: Animation {
        switch curve {
        case .easeOut: .timingCurve(0.2, 0, 0, 1, duration: seconds)
        case .easeInOut: .easeInOut(duration: seconds)
        }
    }
}

extension UIPolicy {
    /// SwiftUI's animation for a tier; nil under Reduce Motion.
    func swiftUI(_ motion: Motion) -> Animation? { animation(motion)?.swiftUI }

    /// Runs a state change with a tier's animation; under Reduce Motion the change is instant. Everything that depends
    /// on the state animates: for one part of a view use `.motion(_:value:)`.
    @MainActor func withMotion(_ motion: Motion, delay: Double = 0, _ body: () -> Void) {
        if let animation = swiftUI(motion) { withAnimation(animation.delay(delay), body) } else { body() }
    }

    /// A change that a click and a key can both start: the click eases it, the key makes it at once. Call it straight
    /// from the action.
    @MainActor func easeIfClicked(_ motion: Motion, _ change: () -> Void) {
        if startedByPointer { withMotion(motion, change) } else { change() }
    }

    // Transitions run only when the change is animated (`withMotion` or `.motion`). Under Reduce Motion each is a
    // 150 ms fade that carries its own animation, because `withMotion` and `.motion` then give none.

    var fade: AnyTransition {
        settings.reduceMotion ? .opacity.animation(Motion.exit.swiftUI) : .opacity
    }

    /// Fades in where parts take turns. What leaves goes at once, so the two never overlap.
    var fadeIn: AnyTransition { .asymmetric(insertion: fade, removal: .identity) }

    /// Grows out of the control that opened it.
    func grow(from anchor: UnitPoint) -> AnyTransition {
        settings.reduceMotion ? fade : .scale(scale: 0.95, anchor: anchor).combined(with: .opacity)
    }

    /// Comes in from an edge and leaves by it.
    func slide(from edge: Edge) -> AnyTransition {
        settings.reduceMotion ? fade : .move(edge: edge).combined(with: .opacity)
    }
}

/// Whether a mouse click started the running action. A key never animates what it starts (principle 5).
@MainActor var startedByPointer: Bool { NSApp.currentEvent?.type == .leftMouseUp }

private struct MotionModifier<Value: Equatable>: ViewModifier {
    let motion: Motion
    let value: Value
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        content.animation(policy.swiftUI(motion), value: value)
    }
}

private struct PressScale: ViewModifier {
    let pressed: Bool
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        // Scoped: only the scale and the dim animate, never the label's own content.
        content.animation(policy.swiftUI(.fast)) {
            $0.scaleEffect(pressed && !policy.settings.reduceMotion ? 0.97 : 1).opacity(pressed ? 0.8 : 1)
        }
    }
}

private struct Hovering: ViewModifier {
    @Binding var hovered: Bool
    @Environment(\.isEnabled) private var enabled

    func body(content: Content) -> some View {
        content.onHover { hovered = $0 }.pointerStyle(enabled ? .link : nil)
    }
}

private struct Shake: ViewModifier {
    let trigger: Int
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        let reach: CGFloat = policy.settings.reduceMotion ? 0 : 6
        content.keyframeAnimator(initialValue: CGFloat(0), trigger: trigger) { view, x in
            view.offset(x: x)
        } keyframes: { _ in
            CubicKeyframe(-reach, duration: 0.06)
            CubicKeyframe(reach, duration: 0.08)
            CubicKeyframe(-reach / 2, duration: 0.08)
            CubicKeyframe(0, duration: 0.08)
        }
    }
}

private struct StaggerIn: ViewModifier {
    let index: Int
    let active: Bool
    @Environment(\.uiPolicy) private var policy
    @State private var shown = false

    func body(content: Content) -> some View {
        content
            .opacity(shown || !active || policy.settings.reduceMotion ? 1 : 0)
            .onAppear { policy.withMotion(.standard, delay: LoadPhase.stagger(index)) { shown = true } }
    }
}

extension View {
    /// Animates this view's changes with a tier when `value` changes; nothing animates under Reduce Motion. For an
    /// open/close flag: `.motion(open ? .standard : .exit, value: open)`.
    func motion(_ motion: Motion, value: some Equatable) -> some View {
        modifier(MotionModifier(motion: motion, value: value))
    }

    /// Changing numbers roll and keep their width. Not for slider values or the histogram.
    func numberRoll(_ value: some Equatable) -> some View {
        monospacedDigit().contentTransition(.numericText()).motion(.standard, value: value)
    }

    /// Shakes an invalid field each time `trigger` changes (count the failed tries). Always show the reason as text too.
    func shake(trigger: Int) -> some View { modifier(Shake(trigger: trigger)) }

    /// A tile of a first load fades in after its neighbours; with `active` false (later loads, scrolling) it is just there.
    func staggerIn(_ index: Int, active: Bool) -> some View { modifier(StaggerIn(index: index, active: active)) }

    /// A style's press answer: 0.97 scale and a dim.
    func pressScale(_ pressed: Bool) -> some View { modifier(PressScale(pressed: pressed)) }

    /// Tracks the pointer and shows the hand cursor while enabled.
    func hovering(_ hovered: Binding<Bool>) -> some View { modifier(Hovering(hovered: hovered)) }

    /// A style's fill. It animates for the pointer only: a change of state from the keyboard is instant.
    func feedbackFill(_ colour: Color, cornerRadius: CGFloat, hovered: Bool, pressed: Bool) -> some View {
        background {
            RoundedRectangle(cornerRadius: cornerRadius).fill(colour)
                .motion(.fast, value: hovered)
                .motion(.fast, value: pressed)
        }
    }
}
