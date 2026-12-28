// SPDX-License-Identifier: GPL-3.0-or-later
// The developing tray's beat, sleep and pegs (S15 §5.1, E10 and E19).
import Testing

@testable import RawflowKit

/// Runs the tray's own clock up to `end`.
private func run(_ tray: inout ExportTray, to end: Double) {
    while let next = tray.next, next <= end { tray.advance(to: next) }
}

@Test
func a_print_hangs_only_after_its_file_is_written() {
    var tray = ExportTray(count: 3)
    tray.begin(at: 0)
    run(&tray, to: 5)
    #expect(tray.tray == [0] && tray.turning.isEmpty && tray.line.allSatisfy { $0 == nil })
    tray.report([0: .saved], at: 5)
    run(&tray, to: 5)
    #expect(tray.turning == [0])
    run(&tray, to: 5.95)
    #expect(tray.line[0] == 0 && tray.tray == [1] && !tray.lightOff)
    tray.report([1: .saved, 2: .saved], at: 6)
    tray.finish(at: 6)
    #expect(!tray.lightOff)
    run(&tray, to: 20)
    #expect(tray.lightOff && tray.tray.isEmpty && tray.next == nil)
}

@Test
func a_stop_or_a_failure_keeps_the_red_light_on() {
    var tray = ExportTray(count: 10)
    tray.begin(at: 0)
    tray.report([0: .saved, 1: .failed("E")], at: 0.1)
    tray.finish(at: 0.2)
    run(&tray, to: 20)
    #expect(!tray.lightOff && tray.line[1] == 1 && tray.missing.count == 9)
    #expect(tray.tray.count == 6 && tray.more == 2 && !tray.tray.contains(1))
    // Again, for what is missing only.
    tray.begin(at: 30)
    #expect(tray.line[0] == 0 && tray.line[1] == nil && tray.outcomes[1] == .waiting)
    tray.report(Dictionary(uniqueKeysWithValues: (1..<10).map { ($0, .saved) }), at: 31)
    tray.finish(at: 31)
    run(&tray, to: 50)
    #expect(tray.lightOff)
}

@Test
func many_files_in_one_beat_turn_together() {
    var tray = ExportTray(count: 200)
    tray.begin(at: 0)
    var beats: [Double] = []
    for i in 0..<160 {
        let at = Double(i) * 0.05
        tray.report([i: .saved], at: at)
        let before = tray.turning
        run(&tray, to: at)
        if before.isEmpty, !tray.turning.isEmpty { beats.append(at) }
        #expect(tray.tray.count <= 6)
    }
    #expect(tray.more > 0 || tray.turning.isEmpty)
    #expect(zip(beats, beats.dropFirst()).allSatisfy { $1 - $0 >= 1.4 })
}

@Test
func a_long_export_sleeps_and_wakes() {
    var tray = ExportTray(count: 750)
    tray.begin(at: 0)
    run(&tray, to: 8.9)
    #expect(!tray.asleep)
    run(&tray, to: 9)
    #expect(tray.asleep && tray.tray.count == 1)
    var now = 10.0
    for nap in [6.0, 4.5, 3, 3] {
        tray.wake(at: now)
        #expect(!tray.asleep)
        run(&tray, to: now + nap - 0.1)
        #expect(!tray.asleep)
        run(&tray, to: now + nap)
        #expect(tray.asleep)
        now += 10
    }
    // The line changes quietly.
    tray.report([0: .saved], at: 60)
    run(&tray, to: 64)
    #expect(tray.asleep && tray.line.contains(0) && tray.fresh.isEmpty)
    // A failure wakes it.
    run(&tray, to: 69.9)
    tray.report([1: .failed("E")], at: 70)
    run(&tray, to: 70)
    #expect(!tray.asleep && tray.tray.contains(1))
    run(&tray, to: 80)
    #expect(tray.asleep && tray.line.contains(1))
    // The end wakes it for good.
    tray.report(Dictionary(uniqueKeysWithValues: (1..<750).map { ($0, .saved) }), at: 90)
    tray.finish(at: 90)
    run(&tray, to: 90.6)
    #expect(!tray.asleep && tray.tray.count == 6 && tray.more == 742)
    run(&tray, to: 200)
    #expect(tray.lightOff && tray.line == (738..<750).map { $0 })

    var short = ExportTray(count: 12)
    short.begin(at: 0)
    run(&short, to: 100)
    #expect(!short.asleep)
}

@Test
func a_failed_photo_keeps_its_peg() {
    var tray = ExportTray(count: 40)
    tray.begin(at: 0)
    var now = 0.0
    for i in 0..<30 {
        tray.report([i: i == 3 ? .failed("E") : .saved], at: now)
        now += 2
        run(&tray, to: now)
    }
    tray.finish(at: now)
    run(&tray, to: now + 20)
    #expect(tray.line.contains(3))
    #expect(tray.line.compactMap { $0 }.filter { $0 != 3 } == Array(19..<30))
}

@Test
func a_page_that_was_away_does_not_replay_the_beats() {
    var tray = ExportTray(count: 30)
    tray.begin(at: 0)
    tray.report(Dictionary(uniqueKeysWithValues: (0..<30).map { ($0, .saved) }), at: 5)
    tray.finish(at: 6)
    tray.advance(to: 100)
    #expect(tray.lightOff && tray.next == nil && tray.fresh.isEmpty)
}

@Test
func a_report_says_what_became_of_each_file() {
    let run = ["a", "b", "c", "c", "d"]
    #expect(
        ExportTray.outcomes(run, written: ["a", "c"], failed: [("d", "E")], whole: true)
            == [.saved, .saved, .saved, .saved, .failed("E")])
    // Stopped: what is not named is not known to be there, nor which of the two files of c is.
    #expect(
        ExportTray.outcomes(run, written: ["a", "c"], failed: [("d", "E")], whole: false)
            == [.saved, .waiting, .waiting, .waiting, .failed("E")])
}

@Test
func the_time_left_is_said_roughly() {
    #expect(ExportTray.timeLeft(elapsed: 10, done: 0, total: 9) == "")
    #expect(ExportTray.timeLeft(elapsed: 10, done: 100, total: 350) == ", about 30 seconds left")
    #expect(ExportTray.timeLeft(elapsed: 60, done: 100, total: 600) == ", about 5 minutes left")
    #expect(ExportTray.timeLeft(elapsed: 10, done: 10, total: 11) == "")
}
