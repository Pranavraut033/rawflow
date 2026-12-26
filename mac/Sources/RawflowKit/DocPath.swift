// SPDX-License-Identifier: GPL-3.0-or-later
// Reading and setting one control's value in the edit document by its S01 path (S10 Q5, S14 §2.11 item 6). This is
// addressing, not photo logic: the core validates the result on render and commit. `strength` is top level;
// `basic.exposure_ev` lives in the `{"basic":{…}}` op; `detail.sharpen.amount` nests inside the `detail` op.
import Foundation
import RawflowProtocol

public enum DocPath {
    /// S01 §3.1 canonical op order.
    static let opOrder = ["basic", "curve", "detail", "effects", "optics", "geometry", "retouch", "local"]

    /// The body of an op from the document's `ops` list (e.g. `DocPath.op(doc, "curve")`).
    public static func op(_ doc: JSON, _ name: String) -> JSON? {
        guard case .array(let ops)? = doc["ops"] else { return nil }
        return ops.first(where: { $0[name] != nil })?[name]
    }

    public static func get(_ doc: JSON, _ path: String) -> JSON? {
        let parts = path.split(separator: ".").map(String.init)
        guard let head = parts.first else { return nil }
        if parts.count == 1 { return doc[head] }
        if head == "normalize" {
            return parts.dropFirst().reduce(doc[head]) { $0?[$1] }
        }
        guard case .array(let ops)? = doc["ops"], let op = ops.first(where: { $0[head] != nil })?[head] else {
            return nil
        }
        return parts.dropFirst().reduce(Optional(op)) { $0?[$1] }
    }

    /// A geometry field. Its controls are the crop tool's, never the Fine-tune panel's.
    public static func isGeometry(_ path: String) -> Bool { path.hasPrefix("geometry.") }

    /// What the crop space depends on: every geometry field but the crop. It changes when the space must be asked again.
    public static func geometryKey(_ doc: JSON) -> String {
        ["rotate", "flip_h", "flip_v", "straighten", "vertical", "horizontal"]
            .map { get(doc, "geometry.\($0)")?.text() ?? "-" }.joined(separator: " ")
    }

    /// Replaces the whole body of `name` in `ops`, or removes it when `body` is nil or an empty object.
    public static func setOp(_ doc: JSON, _ name: String, _ body: JSON?) -> JSON {
        guard case .object(var top) = doc else { return doc }
        var ops: [JSON] = if case .array(let a)? = top["ops"] { a } else { [] }
        if let at = ops.firstIndex(where: { $0[name] != nil }) { ops.remove(at: at) }
        if case .object(let o)? = body, !o.isEmpty {
            let rank = opOrder.firstIndex(of: name) ?? opOrder.count
            let insert = ops.firstIndex { op in
                guard case .object(let o) = op, let key = o.keys.first else { return false }
                return (opOrder.firstIndex(of: key) ?? opOrder.count) > rank
            }
            ops.insert(.object([name: .object(o)]), at: insert ?? ops.count)
        }
        top["ops"] = ops.isEmpty ? nil : .array(ops)
        return .object(top)
    }

    /// The document with `path` set to `value`, or removed when `value` is nil. An op left empty is dropped, and a
    /// new op goes in canonical order.
    public static func set(_ doc: JSON, _ path: String, _ value: JSON?) -> JSON {
        guard case .object(var top) = doc else { return doc }
        let parts = path.split(separator: ".").map(String.init)
        guard let head = parts.first else { return doc }
        if parts.count == 1 {
            top[head] = value
            return .object(top)
        }
        if head == "normalize" {
            let body = top[head] ?? .object([:])
            let next = nested(body, Array(parts.dropFirst()), value)
            if case .object(let o) = next, o.isEmpty { top[head] = nil } else { top[head] = next }
            return .object(top)
        }
        var ops: [JSON] = if case .array(let a)? = top["ops"] { a } else { [] }
        let at = ops.firstIndex { $0[head] != nil }
        let body = at.flatMap { ops[$0][head] } ?? .object([:])
        let next = nested(body, Array(parts.dropFirst()), value)
        if let at { ops.remove(at: at) }
        if case .object(let o) = next, !o.isEmpty {
            let rank = opOrder.firstIndex(of: head) ?? opOrder.count
            let insert = ops.firstIndex { op in
                guard case .object(let o) = op, let name = o.keys.first else { return false }
                return (opOrder.firstIndex(of: name) ?? opOrder.count) > rank
            }
            ops.insert(.object([head: next]), at: insert ?? ops.count)
        }
        top["ops"] = ops.isEmpty ? nil : .array(ops)
        return .object(top)
    }

    private static func nested(_ node: JSON, _ path: [String], _ value: JSON?) -> JSON {
        guard case .object(var o) = node, let key = path.first else { return node }
        if path.count == 1 {
            o[key] = value
        } else {
            let child = nested(o[key] ?? .object([:]), Array(path.dropFirst()), value)
            if case .object(let c) = child, c.isEmpty { o[key] = nil } else { o[key] = child }
        }
        return .object(o)
    }
}
