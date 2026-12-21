// SPDX-License-Identifier: GPL-3.0-or-later
// The one clock for loading (`design/BRAND.md` principle 2): nothing for 200 ms, then a skeleton, then a spinner with
// a label at 3 s; whatever is shown stays at least 500 ms. Pure: the caller passes the time in seconds.

public struct LoadPhase: Equatable, Sendable {
    public enum Stage: Equatable, Sendable {
        case hidden
        case skeleton
        /// The spinner and its label over the still, dimmed skeleton.
        case spinner
    }

    /// Seconds before anything shows.
    public static let showAfter = 0.2
    /// Seconds before the spinner joins the skeleton.
    public static let spinnerAfter = 3.0
    /// The least time, in seconds, a shown skeleton or spinner stays.
    public static let minimumShown = 0.5
    /// One sweep of the shimmer, in seconds.
    public static let shimmer = 1.5

    /// The delay, in seconds, before tile `index` of a first load appears: 40 ms a tile, 300 ms at most.
    public static func stagger(_ index: Int) -> Double {
        min(Double(max(index, 0)) * 0.04, 0.3)
    }

    private var started: Double?
    /// When the loader may go, once loading has ended; nil while loading.
    private var hideAt: Double?

    public init() {}

    /// Loading began or ended. A load that begins while a loader still shows keeps that loader's clock, so it does
    /// not blink.
    public mutating func set(loading: Bool, at now: Double) {
        if loading {
            if started == nil || stage(at: now) == .hidden { started = now }
            hideAt = nil
        } else if let started, hideAt == nil {
            switch stage(at: now) {
            case .hidden: self.started = nil
            case .skeleton: hideAt = max(now, started + Self.showAfter + Self.minimumShown)
            case .spinner: hideAt = max(now, started + Self.spinnerAfter + Self.minimumShown)
            }
        }
    }

    public func stage(at now: Double) -> Stage {
        guard let started else { return .hidden }
        if let hideAt, now >= hideAt { return .hidden }
        if now >= started + Self.spinnerAfter { return .spinner }
        return now >= started + Self.showAfter ? .skeleton : .hidden
    }

    /// When the stage next changes by itself, or nil when it will not.
    public func nextChange(after now: Double) -> Double? {
        guard let started else { return nil }
        if let hideAt { return hideAt > now ? hideAt : nil }
        return [started + Self.showAfter, started + Self.spinnerAfter].first { $0 > now }
    }
}
