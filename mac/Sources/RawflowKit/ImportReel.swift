// SPDX-License-Identifier: GPL-3.0-or-later
// What the Import page knows of each photo on its way off the card (S15 §5.2, E9). The photos and their days are the core's
// (`card_photos`), and so is each photo's news (`JobProgress.files`): nothing here is counted or guessed.
import RawflowProtocol

public struct ImportReel: Equatable, Sendable {
    public enum State: Equatable, Sendable {
        case waiting
        /// Copied, its copy not read back yet.
        case copied
        case checked
        /// Imported earlier, so not copied again.
        case already
        case failed

        /// The only two states drawn clear.
        public var safe: Bool { self == .checked || self == .already }
    }

    public struct Frame: Equatable, Sendable {
        /// The file on the card.
        public let path: String
        public let name: String
        public internal(set) var state: State
        /// The core's estimate by name and size: enough for a word, never for a clear frame.
        let looksImported: Bool
    }

    /// The photos of one capture day.
    public struct Day: Equatable, Sendable {
        /// `YYYY-MM-DD`
        public let date: String
        public let frames: Range<Int>

        public var title: String { BackupWords.day("\(date)T00:00:00", zone: .gmt) }
    }

    /// Frames drawn as one: a strip in the cupboard, a sheet on the light table.
    public struct Piece: Equatable, Identifiable, Sendable {
        public let id: Int
        public let day: Int
        public let frames: Range<Int>
        public let startsDay: Bool
    }

    public private(set) var frames: [Frame] = []
    public private(set) var days: [Day] = []
    /// The photo the last news was about: the core goes trip by trip, which need not be the order here.
    public private(set) var latest: Int?
    /// The files the last import's report calls not copied; nil until it is there.
    public var conflicts: Set<String>?
    private var index: [String: Int] = [:]
    /// News of photos that came before the photos themselves.
    private var early: [String: State] = [:]
    /// The reason codes of failed photos.
    private var reasons: [String: String] = [:]

    public init() {}

    /// `photos` as the core sorts them: by day, then path.
    public mutating func fill(_ photos: [CardPhoto]) {
        frames = photos.map { Frame(path: $0.path, name: $0.name, state: early[$0.path] ?? .waiting, looksImported: $0.already) }
        index = Dictionary(zip(photos.map(\.path), photos.indices), uniquingKeysWith: { first, _ in first })
        days = []
        for (i, photo) in photos.enumerated() {
            if let last = days.last, last.date == photo.day {
                days[days.count - 1] = Day(date: last.date, frames: last.frames.lowerBound..<i + 1)
            } else {
                days.append(Day(date: photo.day, frames: i..<i + 1))
            }
        }
        latest = early.keys.compactMap { index[$0] }.max()
        early = [:]
    }

    /// Steps in the order they came, also those that come after the job's end.
    public mutating func apply(_ steps: [FileStep]) {
        for step in steps {
            let state: State
            switch step.state {
            case .copied: state = .copied
            case .checked: state = .checked
            case .already: state = .already
            case .failed: state = .failed
            case .written, .unchanged: continue  // an export's
            }
            reasons[step.path] = step.reason
            if let i = index[step.path] {
                frames[i].state = state
                latest = i
            } else {
                early[step.path] = state
            }
        }
    }

    public func pieces(of size: Int) -> [Piece] {
        var out: [Piece] = []
        for (d, day) in days.enumerated() {
            for start in stride(from: day.frames.lowerBound, to: day.frames.upperBound, by: size) {
                out.append(
                    Piece(
                        id: out.count, day: d, frames: start..<min(start + size, day.frames.upperBound),
                        startsDay: start == day.frames.lowerBound))
            }
        }
        return out
    }

    /// "212 photos" before anything happened to them, "84 of 212 safe", then "212 safe".
    public func count(_ range: Range<Int>) -> String {
        let states = frames[range].map(\.state)
        let safe = states.count(where: \.safe)
        if safe == states.count { return "\(safe) safe" }
        if states.allSatisfy({ $0 == .waiting }) { return "\(states.count) \(states.count == 1 ? "photo" : "photos")" }
        return "\(safe) of \(states.count) safe"
    }

    /// "Photos 1 to 5", then "Photos 1 to 5, 2 of 5 safe".
    public func title(_ range: Range<Int>) -> String {
        let which = range.count == 1 ? "Photo \(range.upperBound)" : "Photos \(range.lowerBound + 1) to \(range.upperBound)"
        return frames[range].allSatisfy { $0.state == .waiting } ? which : "\(which), \(count(range))"
    }

    /// Why a failed photo is not in the trip as it should be.
    public func why(_ i: Int) -> String {
        let path = frames[i].path
        guard reasons[path] == "name_taken" else { return "Not copied" }
        // The code is the same for the photo and for its camera JPEG; the report has the file.
        guard let conflicts else { return "Not copied, or without its camera JPEG: the name is taken" }
        return conflicts.contains(path)
            ? "Not copied: another photo has this name" : "Its camera JPEG was not copied: another file has this name"
    }

    /// "Photo 12, DSC_0012.NEF: copied and checked".
    public func words(_ i: Int) -> String {
        let frame = frames[i]
        let state =
            switch frame.state {
            case .waiting: frame.looksImported ? "on the card; it looks like one you imported before" : "still on the card"
            case .copied: "copied, not checked yet"
            case .checked: "copied and checked"
            case .already: "imported before"
            case .failed: why(i).prefix(1).lowercased() + why(i).dropFirst()
            }
        return "Photo \(i + 1), \(frame.name): \(state)"
    }
}
