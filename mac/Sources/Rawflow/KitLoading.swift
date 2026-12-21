// SPDX-License-Identifier: GPL-3.0-or-later
// The kit's loaders (`design/BRAND.md` principle 2): the skeleton and its shapes, `.loading`, and images that fade in.
import RawflowKit
import SwiftUI

extension EnvironmentValues {
    /// Set by `.loading` once the spinner shows: the shimmer stops.
    @Entry fileprivate var skeletonStill = false
}

/// One grey block with the shimmer. The sweep's place comes from the clock, so every block on screen sweeps together.
struct Skeleton: View {
    let tokens: Tokens
    var cornerRadius: CGFloat = Scale.Radius.small
    @Environment(\.skeletonStill) private var still
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius)
            .fill(tokens(.text).opacity(0.08))
            .overlay {
                if !still && !policy.settings.reduceMotion {
                    TimelineView(.animation(minimumInterval: 1 / 30)) { context in
                        let time = context.date.timeIntervalSinceReferenceDate
                        let sweep = time.truncatingRemainder(dividingBy: LoadPhase.shimmer) / LoadPhase.shimmer
                        // A band as wide as the block, from just before its left edge to just past its right one.
                        LinearGradient(
                            colors: [.clear, tokens(.text).opacity(0.08), .clear],
                            startPoint: UnitPoint(x: sweep * 2 - 1, y: 0.5), endPoint: UnitPoint(x: sweep * 2, y: 0.5))
                    }
                    .clipShape(.rect(cornerRadius: cornerRadius))
                }
            }
            .accessibilityHidden(true)
    }
}

/// Lines of text to come; the last of several is shorter.
struct SkeletonText: View {
    let tokens: Tokens
    var lines = 1

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            ForEach(0..<lines, id: \.self) { line in
                Skeleton(tokens: tokens).frame(height: Scale.Text.caption.rawValue)
                    .frame(maxWidth: line > 0 && line == lines - 1 ? 120 : .infinity)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A list row to come: a symbol and a line, as tall as the real row.
struct SkeletonRow: View {
    let tokens: Tokens
    var height: CGFloat = UIPolicy.minimumTarget

    var body: some View {
        HStack(spacing: Scale.Space.s) {
            Skeleton(tokens: tokens).frame(width: Scale.Space.l, height: Scale.Space.l)
            SkeletonText(tokens: tokens)
        }
        .frame(height: height)
    }
}

/// A photo or preset tile to come: the picture and its name.
struct SkeletonTile: View {
    let tokens: Tokens
    var aspect: CGFloat = 3 / 2

    var body: some View {
        VStack(spacing: Scale.Space.xs) {
            Skeleton(tokens: tokens, cornerRadius: Scale.Radius.medium).aspectRatio(aspect, contentMode: .fit)
            SkeletonText(tokens: tokens)
        }
    }
}

/// A card to come: a heading and lines in the card's outline.
struct SkeletonCard: View {
    let tokens: Tokens
    var lines = 2

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            Skeleton(tokens: tokens).frame(width: 140, height: Scale.Text.heading.rawValue)
            SkeletonText(tokens: tokens, lines: lines)
        }
        .padding(Scale.Space.m)
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
    }
}

/// Runs `LoadPhase` on the real clock and hands out its stage.
private struct LoadStage: ViewModifier {
    let loading: Bool
    @Binding var stage: LoadPhase.Stage
    @State private var clock = LoadPhase()
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        content.task(id: loading) {
            clock.set(loading: loading, at: Self.now)
            while !Task.isCancelled {
                let now = Self.now
                let next = clock.stage(at: now)
                if next != stage { policy.withMotion(next == .hidden ? .exit : .standard) { stage = next } }
                guard let change = clock.nextChange(after: now) else { return }
                try? await Task.sleep(for: .seconds(change - now))
            }
        }
    }

    private static var now: Double { ProcessInfo.processInfo.systemUptime }
}

private struct Loading<Placeholder: View>: ViewModifier {
    let loading: Bool
    let label: String
    let skeleton: Placeholder
    @State private var stage = LoadPhase.Stage.hidden
    @Environment(\.uiPolicy) private var policy

    func body(content: Content) -> some View {
        let waiting = loading || stage != .hidden
        // The skeleton takes its place from the start, unseen for 200 ms, so nothing shifts when it shows. The content
        // stays in the tree, so its own tasks and state live on.
        ZStack(alignment: .topLeading) {
            content
                .opacity(waiting ? 0 : 1)
                .allowsHitTesting(!waiting)
                .accessibilityHidden(waiting)
            if waiting {
                skeleton
                    .environment(\.skeletonStill, stage == .spinner)
                    .opacity(stage == .hidden ? 0 : stage == .spinner ? 0.4 : 1)
                    .overlay {
                        if stage == .spinner {
                            VStack(spacing: Scale.Space.s) {
                                ProgressView().controlSize(.small)
                                Text(verbatim: label).font(.scale(.label))
                            }
                            .transition(policy.fade)
                        }
                    }
                    .allowsHitTesting(false)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(Text(verbatim: label))
                    .transition(policy.fade)
            }
        }
        .loadStage(loading, $stage)
    }
}

extension View {
    /// Covers this content while it first loads: nothing for 200 ms, `skeleton`, then after 3 s a spinner with `label`,
    /// which names the step ("Reading 24 photos…"). For a reload keep the old content on screen and do not use this.
    func loading(_ isLoading: Bool, label: String, @ViewBuilder skeleton: () -> some View) -> some View {
        modifier(Loading(loading: isLoading, label: label, skeleton: skeleton()))
    }

    /// The loading clock's stage for `loading`, for a loader of the kit's own.
    func loadStage(_ loading: Bool, _ stage: Binding<LoadPhase.Stage>) -> some View {
        modifier(LoadStage(loading: loading, stage: stage))
    }
}

/// A thumbnail in a slot of fixed shape: a skeleton after 200 ms, a 150 ms cross-fade when the image arrives or is
/// replaced, a symbol when it failed. An image that is there from the start does not fade. Never for the photo canvas.
struct FadeImage: View {
    let image: NSImage?
    var failed = false
    var aspect: CGFloat = 3 / 2
    var contentMode = ContentMode.fit
    var cornerRadius: CGFloat = Scale.Radius.small
    let tokens: Tokens
    @State private var stage = LoadPhase.Stage.hidden
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        Rectangle().fill(tokens(.photoSurround))
            .aspectRatio(aspect, contentMode: .fit)
            .overlay {
                if let image {
                    Image(nsImage: image).resizable().aspectRatio(contentMode: contentMode)
                        .id(ObjectIdentifier(image))
                        .transition(policy.fade)
                } else if failed {
                    Image(systemName: "photo.badge.exclamationmark").foregroundStyle(tokens(.muted))
                        .accessibilityLabel("The thumbnail could not be read")
                } else if stage != .hidden {
                    // No hold here: an image that is ready is shown at once.
                    Skeleton(tokens: tokens, cornerRadius: 0)
                        .environment(\.skeletonStill, stage == .spinner)
                        .overlay { if stage == .spinner { ProgressView().controlSize(.small) } }
                        .transition(policy.fade)
                }
            }
            .clipShape(.rect(cornerRadius: cornerRadius))
            .motion(.exit, value: image.map(ObjectIdentifier.init))
            .loadStage(image == nil && !failed, $stage)
    }
}
