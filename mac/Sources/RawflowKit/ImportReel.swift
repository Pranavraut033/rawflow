// SPDX-License-Identifier: GPL-3.0-or-later
// What the Import page knows of each photo on its way off the card (S15 §5.2, E9). The core goes through the photos trip by
// trip in card order and counts one when it is done with it, also one it did not copy because its name was taken. Which
// those are comes only with the report, so no photo is called checked before that.
import RawflowProtocol

public struct ImportReel: Equatable, Sendable {
    public enum State: Equatable, Sendable {
        case waiting
        /// Gone through, but the report is not here yet.
        case copied
        case checked
        case failed(String)
    }

    public struct Frame: Equatable, Sendable {
        /// The file on the card; nil when no progress event named it.
        public internal(set) var path: String?
        public internal(set) var state = State.waiting

        public var name: String? { path.flatMap { $0.split(separator: "/").last }.map(String.init) }
    }

    /// Photos that belong together: a trip, because the engine gives no count for each day yet.
    public struct Day: Equatable, Sendable {
        public let title: String
        public let when: String
        public let frames: Range<Int>
    }

    /// Frames drawn as one: a strip in the cupboard, a sheet on the light table.
    public struct Piece: Equatable, Identifiable, Sendable {
        public let id: Int
        public let day: Int
        public let frames: Range<Int>
        public let startsDay: Bool
    }

    public struct Planned: Equatable, Sendable {
        public let title: String
        public let when: String
        public let photos: Int

        public init(title: String, when: String, photos: Int) {
            (self.title, self.when, self.photos) = (title, when, photos)
        }
    }

    public private(set) var frames: [Frame] = []
    public private(set) var days: [Day] = []
    /// How many the engine has gone through.
    public private(set) var read = 0
    private let card: String
    private let planned: [Planned]

    /// `planned` is an estimate: the first progress event says how many photos there really are.
    public init(card: String, planned: [Planned]) {
        self.card = card.hasSuffix("/") ? card : card + "/"
        self.planned = planned
        lay(planned)
    }

    private mutating func lay(_ parts: [Planned]) {
        days = []
        for part in parts where part.photos > 0 {
            let start = days.last?.frames.upperBound ?? 0
            days.append(Day(title: part.title, when: part.when, frames: start..<start + part.photos))
        }
        let count = days.last?.frames.upperBound ?? 0
        if count != frames.count { frames = Array(repeating: Frame(), count: count) }
    }

    /// The same job then counts the folders it reads and the looks it gives, whose files are not on the card.
    public mutating func progress(_ p: JobProgress) {
        guard let path = p.current, path.hasPrefix(card), p.done > read, p.done <= p.total else { return }
        if p.total != frames.count { lay([Planned(title: "All photos", when: "", photos: p.total)]) }
        for i in read..<p.done { frames[i].state = .copied }
        frames[p.done - 1].path = path
        read = p.done
    }

    /// The report names the files that were not copied; the others that were gone through passed the hash check.
    public mutating func finish(_ report: TripsReport) {
        let done = report.trips.reduce(0) { $0 + $1.report.photosFound }
        if !report.cancelled {
            lay(report.trips.map { t in
                Planned(title: t.name, when: planned.first { $0.title == t.name }?.when ?? "", photos: t.report.photosFound)
            })
        }
        read = min(done, frames.count)
        let left = Set(report.trips.flatMap(\.report.conflicts))
        // One that cannot be placed may be any photo without a name.
        let placed = left.isSubset(of: Set(frames.compactMap(\.path)))
        for i in 0..<read {
            if let path = frames[i].path, left.contains(path) {
                frames[i].state = .failed("Not copied: another photo has this name")
            } else {
                frames[i].state = frames[i].path == nil && !placed ? .copied : .checked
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

    /// "84 of 212 read", then "212 checked".
    public func count(_ range: Range<Int>) -> String {
        let checked = frames[range].count { $0.state == .checked }
        if checked == range.count { return "\(checked) checked" }
        if checked > 0 { return "\(checked) of \(range.count) checked" }
        return "\(max(0, min(read, range.upperBound) - range.lowerBound)) of \(range.count) read"
    }

    /// "Photo 12, DSC_0012.NEF: copied and checked".
    public func words(_ i: Int) -> String {
        let state =
            switch frames[i].state {
            case .waiting: "still on the card"
            case .copied: "read, not confirmed yet"
            case .checked: "copied and checked"
            case .failed(let why): why.prefix(1).lowercased() + why.dropFirst()
            }
        return "Photo \(i + 1)\(frames[i].name.map { ", \($0)" } ?? ""): \(state)"
    }
}
