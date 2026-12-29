// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A36: the accessibility policy as plain values.
import CoreGraphics
import Testing

@testable import RawflowKit

private final class RecordingAnnouncer: Announcer {
    var posted: [String] = []
    func announce(_ text: String) { posted.append(text) }
}

@Test
func s14_a36_accessibility_policy() {
    let announcer = RecordingAnnouncer()
    let slide = Motion(seconds: 0.2)

    // Reduce motion on: every animation handed out is nil; off: the animation is kept.
    var policy = UIPolicy(settings: AccessibilitySettings(reduceMotion: true), announcer: announcer)
    #expect(policy.animation(slide) == nil)
    #expect(policy.animation(Motion(seconds: 0)) == nil)
    policy.settings.reduceMotion = false
    #expect(policy.animation(slide) == slide)

    // Reduce transparency off: glass on the toasts only; on: solid `surface`.
    for region in ChromeRegion.allCases {
        #expect((policy.backdrop(region) == .glass) == (region == .toast), "\(region)")
    }
    #expect(policy.backdrop(.photoCanvas) == .solid(.photoSurround))
    policy.settings.reduceTransparency = true
    #expect(policy.backdrop(.toast) == .solid(.surface))
    for region in ChromeRegion.allCases {
        #expect(policy.backdrop(region) != .glass, "\(region)")
    }

    // Focus ring 2 pt in `text`; targets at least 24 × 24; focus order as on screen.
    #expect(UIPolicy.focusRingWidth == 2)
    #expect(UIPolicy.focusRingToken == .text)
    #expect(UIPolicy.minimumTarget == 24)
    #expect(
        UIPolicy.focusOrder == [
            .topBar, .presets, .photo, .rightPanel, .toolStrip, .filmstrip, .helpLine,
        ])

    // A commit, an undo and an error each post one announcement; an empty core message posts none.
    policy.announce("Exposure +0.50")
    policy.announce("Undo Exposure +0.50")
    policy.announce("This photo's edit could not be read.")
    #expect(announcer.posted.count == 3)
    policy.announce("")
    #expect(announcer.posted.count == 3)
}

@Test
func s14_a36_focus_order_steps() {
    // The Edit view has no presets panel yet, and its top bar is the system toolbar.
    let present: Set<FocusStop> = [.toolStrip, .photo, .rightPanel, .filmstrip, .helpLine]
    func walk(from start: FocusStop?, backward: Bool, fka: Bool) -> [FocusStop] {
        var seen: [FocusStop] = []
        var at = start
        for _ in 0..<present.count {
            guard let next = UIPolicy.nextStop(from: at, backward: backward, present: present, fullKeyboardAccess: fka)
            else { break }
            seen.append(next)
            at = next
        }
        return seen
    }

    // With Full Keyboard Access, Tab follows `focusOrder`, wrapping round; ⇧Tab is the reverse.
    #expect(walk(from: .toolStrip, backward: false, fka: true) == [
        .filmstrip, .helpLine, .photo, .rightPanel, .toolStrip,
    ])
    #expect(walk(from: .toolStrip, backward: true, fka: true) == [
        .rightPanel, .photo, .helpLine, .filmstrip, .toolStrip,
    ])
    // Without it, native stops (the top bar) cannot take focus and are skipped, in the same order.
    let barred = present.union([.topBar])
    #expect(UIPolicy.nextStop(from: .helpLine, backward: false, present: barred, fullKeyboardAccess: true) == .topBar)
    #expect(UIPolicy.nextStop(from: .helpLine, backward: false, present: barred, fullKeyboardAccess: false) == .photo)
    #expect(UIPolicy.nextStop(from: .photo, backward: true, present: present, fullKeyboardAccess: false) == .helpLine)
    // Nothing focused yet: the first stop. One stop alone has nowhere to go.
    #expect(UIPolicy.nextStop(from: nil, backward: false, present: present, fullKeyboardAccess: true) == .photo)
    #expect(UIPolicy.nextStop(from: nil, backward: false, present: present, fullKeyboardAccess: false) == .photo)
    #expect(UIPolicy.nextStop(from: .photo, backward: false, present: [.photo], fullKeyboardAccess: true) == nil)
    // Absent stops (presets, top bar) are never chosen.
    for fka in [true, false] {
        #expect(!walk(from: nil, backward: false, fka: fka).contains(.presets))
        #expect(!walk(from: nil, backward: false, fka: fka).contains(.topBar))
    }
}

@Test
func s14_a36_split_divider_geometry() {
    // A 3:2 frame fitted into a wider container is centred with bars left and right.
    let photo = SplitGeometry.fit(CGSize(width: 1500, height: 1000), in: CGSize(width: 1000, height: 400))
    #expect(photo == CGRect(x: 200, y: 0, width: 600, height: 400))
    // A smaller drag frame of the same photo takes the same rect, so the halves line up.
    #expect(SplitGeometry.fit(CGSize(width: 750, height: 500), in: CGSize(width: 1000, height: 400)) == photo)
    #expect(SplitGeometry.fit(.zero, in: CGSize(width: 10, height: 10)) == .zero)

    var split = SplitGeometry()
    #expect(split.fraction == 0.5)
    #expect(split.dividerX(photo: photo) == 500)
    #expect(split.beforeRect(photo: photo) == CGRect(x: 200, y: 0, width: 300, height: 400))

    // Dragging follows the pointer and stops at the photo's edges.
    split.drag(toX: 350, photo: photo)
    #expect(split.fraction == 0.25)
    split.drag(toX: -40, photo: photo)
    #expect(split.fraction == 0)
    #expect(split.beforeRect(photo: photo).width == 0)
    split.drag(toX: 5000, photo: photo)
    #expect(split.fraction == 1)
    split.drag(toX: 300, photo: .zero)
    #expect(split.fraction == 1, "an empty photo rect changes nothing")

    // Keys and VoiceOver move it by 5 % of the photo, clamped; a value that is not finite recentres it.
    split.move(-2)
    #expect(abs(split.fraction - 0.9) < 1e-9)
    split.move(40)
    #expect(split.fraction == 1)
    split.set(.nan)
    #expect(split.fraction == 0.5)
    #expect(SplitGeometry(fraction: -3).fraction == 0)
}
