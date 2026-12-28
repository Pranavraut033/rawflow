// SPDX-License-Identifier: GPL-3.0-or-later
// A link into Settings opens the tab that holds its row.
import Testing

@testable import RawflowKit

@Test
func a_settings_row_stands_on_its_tab() {
    #expect(SettingsRow.importPage.tab == .general)
    #expect(SettingsRow.accounts.tab == .accounts && SettingsRow.googlePhotos.tab == .accounts)
    #expect(SettingsRow.extra("subject").tab == .extras)
}
