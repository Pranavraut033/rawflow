// SPDX-License-Identifier: GPL-3.0-or-later
import Testing

@testable import Rawflow

@Test
func left_out_files_are_named_by_kind() {
    #expect(CardModel.leftOutText([:]) == nil)
    #expect(CardModel.leftOutText(["hif": 1]) == "1 file rawflow cannot import stays on the card: 1 HIF.")
    #expect(
        CardModel.leftOutText(["mxf": 1, "hif": 2, "no extension": 1])
            == "4 files rawflow cannot import stay on the card: 2 HIF, 1 MXF, 1 without an extension.")
}
