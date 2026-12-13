// SPDX-License-Identifier: GPL-3.0-or-later
// What the client adds to the generated protocol types (RawflowProtocol, S14 §2.10 item 4): the reply plumbing of the
// envelope, conveniences on the JSON value, and conformances the views need. No wire type is declared here.
import Foundation
import RawflowProtocol

// MARK: - Envelope (S14 §3.1, §3.7)

/// The keys that tell a reply from an event: a reply has `id`. `hasOk` is whether the line has an `ok` key: the
/// generated `ReplyLine` reads `"ok":null` as no `ok`, and a reply holds exactly one of `ok` or `err` (S14 §3.7);
/// serve's own reader refuses a line with both, and so does `ServeClient`.
struct ReplyKeys: Decodable {
    let id: Int?
    let hasOk: Bool

    private enum Keys: String, CodingKey { case id, ok }

    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        id = try? c.decodeIfPresent(Int.self, forKey: .id)
        hasOk = c.contains(.ok)
    }
}

/// What `ServeClient` reads of an event whose payload did not decode: a `job_done` has `result`, a `job_failed` has
/// `error`, and both have `job` and `kind`.
struct UnreadJobEnd: Decodable {
    struct Payload: Decodable {
        let job: JobId
        let kind: JobKind
        let result: JSON?
        let error: JSON?
    }

    let payload: Payload
}

/// A reply's `ok`, decoded as the command's response type.
struct OkBox<T: Decodable>: Decodable {
    let ok: T
}

// MARK: - The JSON value

extension JSON {
    /// A value as JSON: what a typed request looks like in `Request.req`.
    public init(encoding value: some Encodable) throws {
        self = try JSONDecoder().decode(JSON.self, from: JSONEncoder().encode(value))
    }

    /// A number as a double, for slider values.
    public var number: Double? {
        switch self {
        case .int(let i): Double(i)
        case .double(let d): d
        default: nil
        }
    }

    public var string: String? {
        if case .string(let s) = self { s } else { nil }
    }

    public subscript(key: String) -> JSON? {
        if case .object(let o) = self { o[key] } else { nil }
    }

    /// A slider value: integral values are written as integers, as Rust's `{}` prints them (S14 §2.11 item 7).
    public static func number(_ value: Double) -> JSON {
        if value.rounded() == value, let i = Int64(exactly: value) { return .int(i) }
        return .double(value)
    }

    /// Compact UTF-8 JSON text, as `doc_json` carries it.
    public func text() -> String {
        (try? String(decoding: JSONEncoder().encode(self), as: UTF8.self)) ?? "null"
    }
}

// MARK: - Conformances and accessors

/// S09 `IpcError`, unchanged. `message` is the core's text; the client never writes its own for a core error.
extension IPCError: Error {
    /// `E_PREVIEW_SUPERSEDED` and `E_PREVIEW_SESSION` are never shown (S14 §2.7 item 3).
    public var silent: Bool { code == .ePreviewSuperseded || code == .ePreviewSession }
}

extension Backend {
    public var isGPU: Bool { if case .gpu = self { true } else { false } }
}

extension ItemKey {
    public var hash: String? { if case .hash(let h) = self { h } else { nil } }
}

extension StateDoc {
    /// The document as JSON when it is `Current`; the client keeps it in that form (S10 Q5).
    public var doc: JSON? { if case .current(let d) = self { try? JSON(encoding: d) } else { nil } }
}

extension Item: Identifiable {
    public var id: ItemKey { key }
}

extension HistoryEntry: Identifiable {
    public var id: Int { seq }
}

extension PresetEntry: Identifiable {}
extension PanelSection: Identifiable {}
extension PanelControl: Identifiable {}

/// What the app hears from its client: serve's events, and the client's own news that serve stopped.
public enum ClientEvent: Sendable, Equatable {
    case serve(ServeEvent)
    /// Serve exited, crashed or broke the pipe; the text is the last stderr line (S14 §2.8 item 3).
    case stopped(lastStderr: String)
}
