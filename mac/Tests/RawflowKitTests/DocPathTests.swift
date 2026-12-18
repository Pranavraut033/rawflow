// SPDX-License-Identifier: GPL-3.0-or-later
import RawflowProtocol
import Testing

@testable import RawflowKit

@Test
func op_reads_from_ops_list() {
    let doc = DocPath.set(JSON.object(["v": .int(2)]), "curve.luma", .array([
        .array([.int(0), .int(0)]), .array([.double(0.5), .double(0.7)]), .array([.int(1), .int(1)]),
    ]))
    #expect(DocPath.get(doc, "curve") == nil)
    let curve = DocPath.op(doc, "curve")
    #expect(curve != nil)
    #expect(curve.flatMap { DocPath.get($0, "luma") } != nil)
    #expect(DocPath.op(doc, "missing") == nil)
}

@Test
func geometry_key_follows_every_field_but_the_crop() {
    let doc = JSON.object([:])
    let key = DocPath.geometryKey(doc)
    for (path, value) in [
        ("rotate", JSON.int(90)), ("flip_h", .bool(true)), ("flip_v", .bool(true)), ("straighten", .double(2.5)),
    ] {
        #expect(DocPath.geometryKey(DocPath.set(doc, "geometry.\(path)", value)) != key, "\(path)")
    }
    #expect(DocPath.geometryKey(DocPath.set(doc, "geometry.crop", .array([.int(0), .int(0), .int(1), .int(1)]))) == key)
}
