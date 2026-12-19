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
        ("vertical", .double(15)), ("horizontal", .double(-20)),
    ] {
        #expect(DocPath.geometryKey(DocPath.set(doc, "geometry.\(path)", value)) != key, "\(path)")
    }
    #expect(DocPath.geometryKey(DocPath.set(doc, "geometry.crop", .array([.int(0), .int(0), .int(1), .int(1)]))) == key)
}

@Test
func set_op_replaces_and_removes_whole_op() {
    let base = DocPath.set(JSON.object(["v": .int(2)]), "basic.exposure_ev", .double(0.5))
    let originalGeo = DocPath.op(DocPath.set(base, "geometry.rotate", .int(90)), "geometry")
    var edited = DocPath.set(base, "geometry.rotate", .int(180))
    edited = DocPath.set(edited, "geometry.vertical", .double(25))
    let restored = DocPath.setOp(edited, "geometry", originalGeo)
    #expect(DocPath.get(restored, "geometry.rotate") == .int(90))
    #expect(DocPath.get(restored, "geometry.vertical") == nil)
    #expect(DocPath.get(restored, "basic.exposure_ev") == .double(0.5))
    let removed = DocPath.setOp(restored, "geometry", nil)
    #expect(DocPath.op(removed, "geometry") == nil)
    #expect(DocPath.get(removed, "basic.exposure_ev") == .double(0.5))
}
