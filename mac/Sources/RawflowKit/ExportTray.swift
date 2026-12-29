// SPDX-License-Identifier: GPL-3.0-or-later
// The developing tray of the Export page (S15 §5.1) as a pure state machine: which photos lie in the tray, which turn
// into their edit, which hang on the line, and when the tray sleeps. Files are saved at their own speed; the tray keeps
// one fixed beat and shows what was saved in it together. The caller passes the time in seconds and calls `advance`
// at `next`. Photos are known by their place in the run, from 0.

extension Motion {
    /// The negative turns into the edited photo.
    public static let develop = Motion(seconds: ExportTray.develop, curve: .easeInOut)
    /// A print is hung on the line.
    public static let hang = Motion(seconds: 0.5)
    /// A section opens in place.
    public static let unfold = Motion(seconds: 0.24)
}

public struct ExportTray: Equatable, Sendable {
    public enum Outcome: Equatable, Sendable {
        case waiting, saved
        /// The engine's code.
        case failed(String)
    }

    /// One beat: the negatives are seen, turn into their edits, and rest.
    public static let seen = 0.6
    public static let develop = 0.7
    public static let rest = 0.2
    public static let beat = seen + develop + rest
    /// Seconds before the tray falls asleep, and how long the pointer wakes it each time.
    public static let awake = 9.0
    public static let naps = [6.0, 4.5, 3.0]
    public static let shown = 6
    public static let pegs = 12
    static let failedPegs = 4

    public private(set) var outcomes: [Outcome]
    /// The photos in the tray.
    public private(set) var tray: [Int] = []
    /// "and 24 more": those of this beat, or left after Stop, that have no room in the tray.
    public private(set) var more = 0
    /// What finished in this beat, in the tray or not. A saved one shows its edit.
    public private(set) var turning: Set<Int> = []
    /// The photo on each peg.
    public private(set) var line: [Int?]
    /// Hung last and with a swing; empty when the line changed quietly.
    public private(set) var fresh: Set<Int> = []
    public private(set) var asleepSince: Double?
    public private(set) var running = false
    /// When `advance` has something to do; nil until a file is reported.
    public private(set) var next: Double?

    private var hung: [Bool]
    private var order: [Int] = []
    /// More than one photo finished in a beat, so the tray holds several.
    private var many = false
    /// The negatives have been seen and nothing finished yet.
    private var idle = false
    private var wakeUntil = 0.0
    private var woken = 0
    private var quietBeats = 0

    public init(count: Int = 0) {
        outcomes = Array(repeating: .waiting, count: count)
        hung = Array(repeating: false, count: count)
        line = Array(repeating: nil, count: Self.pegs)
        lay()
    }

    public var count: Int { outcomes.count }
    public var asleep: Bool { asleepSince != nil }
    public var saved: Int { outcomes.count { $0 == .saved } }
    public var waiting: Int { outcomes.count { $0 == .waiting } }
    public var missing: [Int] { outcomes.indices.filter { outcomes[$0] != .saved } }
    public var failed: [Int] { outcomes.indices.filter { isFailed($0) } }
    /// Every file is written and every print hangs: the red light goes off.
    public var lightOff: Bool { count > 0 && missing.isEmpty && hung.allSatisfy { $0 } }

    // MARK: What happens

    /// A run starts, or starts again for what is missing.
    public mutating func begin(at now: Double) {
        if !turning.isEmpty { hang(turning, quiet: true) }
        for i in missing {
            outcomes[i] = .waiting
            hung[i] = false
        }
        order.removeAll { !hung[$0] }
        line = line.map { $0.flatMap { hung[$0] ? $0 : nil } }
        (running, many, idle, turning, fresh, asleepSince) = (true, false, false, [], [], nil)
        (wakeUntil, woken) = (now + Self.awake, 0)
        lay()
        next = now + Self.seen
    }

    /// Files the engine is done with. A photo is `saved` only once its file is written.
    public mutating func report(_ new: [Int: Outcome], at now: Double) {
        for (i, outcome) in new where outcomes.indices.contains(i) { outcomes[i] = outcome }
        // Also news that comes after the run ended, when the tray has stopped.
        if idle || next == nil, !finished.isEmpty { (idle, next) = (false, now) }
    }

    /// The run ended, also by Stop. The tray wakes for good.
    public mutating func finish(at now: Double) {
        running = false
        if idle || next == nil { (idle, next) = (false, now) }
    }

    /// The pointer is on the room.
    public mutating func wake(at now: Double) {
        guard asleep else { return }
        wakeUntil = now + Self.naps[min(woken, Self.naps.count - 1)]
        woken += 1
        rouse(now)
    }

    public mutating func advance(to now: Double) {
        guard let due = next else { return }
        if now - due > Self.beat * 2 {
            // Nobody was looking: what finished meanwhile hangs already.
            hang(turning.union(finished), quiet: true)
            turning = []
            lay()
            tick(now)
        } else {
            while let at = next, at <= now { tick(at) }
        }
    }

    // MARK: The beat

    private var unhung: [Int] { hung.indices.filter { !hung[$0] } }
    private var finished: [Int] { unhung.filter { outcomes[$0] != .waiting } }
    private func isFailed(_ i: Int) -> Bool { if case .failed = outcomes[i] { true } else { false } }

    private mutating func tick(_ now: Double) {
        next = nil
        if !turning.isEmpty {
            hang(turning, quiet: false)
            (turning, more) = ([], 0)
            refill()
            next = now + Self.seen
            return
        }
        let done = finished
        if done.contains(where: isFailed) { wakeUntil = max(wakeUntil, now + 2 * Self.beat) }
        if running, count > Self.pegs, now >= wakeUntil { return sleep(now, done) }
        if asleep { return rouse(now) }
        if done.isEmpty {
            if running {
                idle = true
                if count > Self.pegs { next = wakeUntil }
            } else {
                lay()
                more = unhung.count - tray.count
            }
            return
        }
        // A photo is always seen as a negative first.
        if done.count > 1 { many = true }
        if tray.count < min(slots, unhung.count) || !tray.contains(where: done.contains) {
            lay()
            next = now + Self.seen
            return
        }
        turning = Set(done)
        more = done.count - tray.count(where: turning.contains)
        next = now + Self.develop + Self.rest
    }

    private mutating func sleep(_ now: Double, _ done: [Int]) {
        if !asleep { (asleepSince, quietBeats) = (now, 0) }
        if !done.isEmpty {
            quietBeats += 1
            if quietBeats % 3 == 0 { hang(Set(done), quiet: true) }
            next = now + Self.beat
        } else {
            idle = true
        }
        tray = Array((unhung.filter { outcomes[$0] == .waiting } + unhung).prefix(1))
    }

    private mutating func rouse(_ now: Double) {
        (asleepSince, idle) = (nil, false)
        lay()
        next = now + Self.seen
    }

    // MARK: The tray and the line

    private var slots: Int { many ? Self.shown : 1 }

    /// Not hung yet: failed ones first, then saved, then waiting.
    private var pool: [Int] {
        let all = unhung
        return all.filter(isFailed) + all.filter { outcomes[$0] == .saved } + all.filter { outcomes[$0] == .waiting }
    }

    private mutating func lay() {
        if finished.count > 1 { many = true }
        tray = pool.prefix(slots).sorted()
        more = 0
    }

    /// New negatives take the places that came free; the others stay where they lie.
    private mutating func refill() {
        var rest = pool.filter { !tray.contains($0) }[...]
        tray = tray.compactMap { hung[$0] ? rest.popFirst() : $0 }
        while tray.count < slots, let i = rest.popFirst() { tray.append(i) }
    }

    /// Up to 12 photos have a peg each. With more, the line shows the latest in order, and a failed one keeps its peg.
    private mutating func hang(_ ids: Set<Int>, quiet: Bool) {
        for i in ids.sorted() {
            hung[i] = true
            order.append(i)
        }
        fresh = quiet ? [] : ids
        if count <= Self.pegs {
            for i in ids { line[i] = i }
            return
        }
        let bad = order.filter(isFailed).suffix(Self.failedPegs)
        var good = order.filter { !isFailed($0) }.suffix(Self.pegs - bad.count).sorted()[...]
        var pegs = [Int?](repeating: nil, count: Self.pegs)
        for i in bad { if let at = line.firstIndex(of: i) { pegs[at] = i } }
        for i in bad where !pegs.contains(i) {
            var at = min(Self.pegs - 1, good.count { $0 < i })
            while pegs[at] != nil { at = (at + Self.pegs - 1) % Self.pegs }
            pegs[at] = i
        }
        for at in pegs.indices where pegs[at] == nil { pegs[at] = good.popFirst() }
        line = pegs
    }

    // MARK: Reading the engine

    /// Each file's outcome from a report that names photos only. `whole`: the run was not stopped, so a file it does not
    /// name was there already. When a photo's versions ended differently the report does not say which, so none counts as
    /// saved.
    public static func outcomes(
        _ hashes: [String], written: [String], failed: [(hash: String, code: String)], whole: Bool
    ) -> [Outcome] {
        let total = Dictionary(hashes.map { ($0, 1) }, uniquingKeysWith: +)
        let good = Dictionary(written.map { ($0, 1) }, uniquingKeysWith: +)
        let codes = Dictionary(failed.map { ($0.hash, $0.code) }, uniquingKeysWith: { first, _ in first })
        return hashes.map { hash in
            if let code = codes[hash] { return .failed(code) }
            return whole || good[hash] == total[hash] ? .saved : .waiting
        }
    }

    /// ", about 30 seconds left" from the speed so far; empty when there is nothing to go by or it is nearly over.
    public static func timeLeft(elapsed: Double, done: Int, total: Int) -> String {
        guard done > 0, total > done else { return "" }
        let seconds = elapsed / Double(done) * Double(total - done)
        if seconds > 90 { return ", about \(Int((seconds / 60).rounded())) minutes left" }
        return seconds > 5 ? ", about \(Int((seconds / 10).rounded(.up)) * 10) seconds left" : ""
    }
}
