// SPDX-License-Identifier: GPL-3.0-or-later
// The window's view switching and its job tray (native parity, Shell).
import RawflowProtocol
import Testing

@testable import RawflowKit

@Test
func back_returns_to_the_last_workspace() {
    var nav = Navigation(view: .library)
    #expect(!nav.canGoBack)
    nav.back()
    #expect(nav.view == .library)

    nav.go(.edit)
    nav.go(.settings)
    nav.go(.card)  // a view opened over another keeps Edit as the way back
    #expect(nav.canGoBack)
    nav.back()
    #expect(nav.view == .edit)

    nav.go(.library)
    nav.go(.export)
    nav.back()
    #expect(nav.view == .library)
}

@Test
func tray_shows_reading_and_card_jobs_only() {
    func p(_ job: Int, _ kind: JobKind) -> JobProgress {
        JobProgress(current: nil, done: 1, job: job, kind: kind, total: 3)
    }
    let jobs: [JobId: JobProgress] = [3: p(3, .cardImport), 1: p(1, .scan), 2: p(2, .exportRun), 4: p(4, .hashPending)]
    #expect(Navigation.tray(jobs, view: .library).map(\.label) == ["Reading folder…", "Card…", "Reading folder…"])
    #expect(Navigation.tray(jobs, view: .card).map(\.progress.job) == [1, 4])
}

@Test
func shortcut_keys_read_as_symbols() {
    #expect(KeyMenuItem.symbols("Shift+Cmd+Z") == "⇧⌘Z")
    #expect(KeyMenuItem.symbols("Alt+ArrowLeft") == "⌥←")
    #expect(KeyMenuItem.symbols("Cmd+Plus") == "⌘+")
}
