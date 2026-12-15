// SPDX-License-Identifier: GPL-3.0-or-later
import RawflowProtocol
import Testing

@testable import RawflowKit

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
