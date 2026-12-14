// SPDX-License-Identifier: GPL-3.0-or-later
// When the Look cards' thumbnails are asked for (Tauri `useLookThumbs`): a document change restarts a settle, then
// the ids still missing for that document go in batches of at most 6, one batch at a time (the core's Look lane is
// latest-wins, so a second batch in flight would cancel the first). Thumbs already drawn stay until replaced; this
// type only schedules.
import Foundation

public struct LookThumbs: Sendable {
    public static let settle = 0.4
    public static let batchSize = 6

    private var key: String?
    private var changedAt = 0.0
    private var asked: Set<String> = []
    private var inFlight = false

    public init() {}

    /// Seconds of settle left at `now`; 0 when the next batch may go.
    public func remaining(at now: Double) -> Double {
        key == nil ? 0 : max(0, changedAt + Self.settle - now)
    }

    /// The next batch to ask for, empty when settling, when one is in flight, or when everything was asked.
    public mutating func next(key: String, ids: [String], now: Double) -> [String] {
        if key != self.key {
            self.key = key
            changedAt = now
            asked = []
        }
        guard !inFlight, remaining(at: now) == 0 else { return [] }
        let batch = Array(ids.filter { !asked.contains($0) }.prefix(Self.batchSize))
        inFlight = !batch.isEmpty
        return batch
    }

    /// The batch answered or failed. Either way its ids are not asked again for `key`: a failed batch is retried
    /// only after the document changes (ponytail: no backoff timer; add one if a transient error shows blank cards).
    public mutating func done(_ batch: [String], key: String) {
        inFlight = false
        if key == self.key { asked.formUnion(batch) }
    }
}
