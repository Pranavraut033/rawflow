// SPDX-License-Identifier: GPL-3.0-or-later
// The window's view switching and its job tray (native parity, Shell).
import RawflowProtocol
import Testing

@testable import RawflowKit

@Test
func back_follows_the_views_visited() {
    var nav = Navigation(view: .library)
    #expect(!nav.canGoBack)
    nav.back()
    #expect(nav.view == .library)

    nav.go(.card)
    nav.go(.export)
    nav.go(.export)  // already here
    #expect(nav.escGoesBack)
    nav.back()
    #expect(nav.view == .card)
    nav.back()
    #expect(nav.view == .library && !nav.canGoBack)

    // Edit keeps Esc for itself, but Back works.
    nav.go(.edit)
    #expect(nav.canGoBack && !nav.escGoesBack)
    nav.go(.settings)
    nav.back()
    #expect(nav.view == .edit)
}

@Test
func going_to_and_fro_does_not_pile_up() {
    var nav = Navigation(view: .library)
    for _ in 0..<5 {
        nav.go(.edit)
        nav.go(.library)
    }
    nav.go(.card)
    var back: [AppView] = []
    while nav.canGoBack {
        nav.back()
        back.append(nav.view)
    }
    #expect(back == [.library, .edit])
}

@Test
func back_skips_a_page_that_is_hidden_now() {
    var nav = Navigation(view: .library)
    nav.go(.backups)
    nav.go(.settings)
    nav.forget([.backups, .backUp])
    nav.back()
    #expect(nav.view == .library && !nav.canGoBack)
}

@Test
func tray_shows_long_jobs_away_from_their_own_view() {
    func p(_ job: Int, _ kind: JobKind) -> JobProgress {
        JobProgress(current: nil, done: 1, job: job, kind: kind, total: 3)
    }
    let jobs: [JobId: JobProgress] = [
        3: p(3, .cardImport), 1: p(1, .scan), 2: p(2, .exportRun), 4: p(4, .cardBackup), 5: p(5, .pasteBatch),
        6: p(6, .backupCheck),
    ]
    #expect(
        Navigation.tray(jobs, view: .library).map(\.label) == [
            "Reading folder…", "Exporting…", "Importing…", "Backing up…", "Checking backups…",
        ])
    #expect(Navigation.tray(jobs, view: .card).map(\.progress.job) == [1, 2, 4, 6])
    #expect(Navigation.tray(jobs, view: .export).map(\.progress.job) == [1, 3, 4, 6])
    #expect(Navigation.tray(jobs, view: .backUp).map(\.progress.job) == [1, 2, 3, 6])
}

@Test
func shortcut_keys_read_as_symbols() {
    #expect(KeyMenuItem.symbols("Shift+Cmd+Z") == "⇧⌘Z")
    #expect(KeyMenuItem.symbols("Alt+ArrowLeft") == "⌥←")
    #expect(KeyMenuItem.symbols("Cmd+Plus") == "⌘+")
}
