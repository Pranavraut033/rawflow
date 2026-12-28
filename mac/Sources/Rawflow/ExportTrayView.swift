// SPDX-License-Identifier: GPL-3.0-or-later
// The room of the Export page (S15 §5.1): negatives lie in a tray under a red light, and each turns into the edited photo
// and is hung on the line once its file is written. `RawflowKit/ExportTray.swift` decides what lies where and when; this
// draws it. The words beside the room say the same, so VoiceOver skips it.
import AppKit
import RawflowKit
import SwiftUI

struct ExportRoom: View {
    let model: ExportModel
    let tokens: Tokens
    /// The app can be seen: not hidden, minimised or covered.
    @State private var inSight = NSApp?.occlusionState.contains(.visible) ?? true
    @Environment(\.uiPolicy) private var policy

    private var tray: ExportTray { model.tray }

    private struct Tick: Equatable {
        let next: Double?
        let inSight: Bool
    }

    var body: some View {
        VStack(spacing: Scale.Space.l) {
            line
            TrayBasin(model: model, tray: tray, inSight: inSight, tokens: tokens)
            Text(verbatim: tray.asleep ? "Still working: \(tray.saved) of \(tray.count) saved\(model.timeLeft)" : " ")
                .font(.scale(.body)).monospacedDigit().foregroundStyle(tokens(Matter.roomText)).lineLimit(1)
        }
        .padding(Scale.Space.l)
        .frame(maxWidth: .infinity)
        // The light and the dimming lie behind the line: neither may tint a print.
        .background { wall.motion(.large, value: tray.lightOff).motion(.large, value: tray.asleep) }
        .clipShape(.rect(cornerRadius: Scale.Radius.medium))
        .contentShape(.rect)
        .onContinuousHover { phase in
            if case .active = phase, model.tray.asleep { model.tray.wake(at: ExportModel.now) }
        }
        .accessibilityHidden(true)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didChangeOcclusionStateNotification)) { _ in
            inSight = NSApp.occlusionState.contains(.visible)
        }
        .task(id: Tick(next: tray.next, inSight: inSight)) {
            guard inSight, let next = tray.next else { return }
            try? await Task.sleep(for: .seconds(max(0, next - ExportModel.now)))
            if !Task.isCancelled { model.tray.advance(to: max(next, ExportModel.now)) }
        }
        .task(id: wanted) { await model.readPictures(wanted) }
    }

    /// The pictures on show; before a run also those of its first beat and its last prints, so they are there in time.
    private var wanted: [Int] {
        var list = tray.tray + tray.line.compactMap { $0 }
        if case .idle = model.run {
            list += Array(0..<min(tray.count, ExportTray.shown)) + Array(max(0, tray.count - ExportTray.pegs)..<tray.count)
        }
        return list
    }

    private var wall: some View {
        ZStack {
            Rectangle().fill(tokens(.surface))
            RadialGradient(
                colors: [tokens(Matter.roomNear), tokens(Matter.roomMid), tokens(Matter.roomFar)],
                center: .top, startRadius: 0, endRadius: 560
            )
            .opacity(tray.lightOff ? 0 : 1)
            Rectangle().fill(.black).opacity(tray.asleep ? 0.38 : 0)
        }
    }

    private var line: some View {
        HStack(alignment: .top, spacing: Scale.Space.s) {
            ForEach(Array(tray.line.enumerated()), id: \.offset) { at, photo in
                // An empty peg keeps the room of a print, so the line never changes its height.
                Color.clear.aspectRatio(1, contentMode: .fit)
                    .overlay(alignment: .top) {
                        if let photo {
                            HungPrint(
                                photo: photo, failed: failed(photo), swings: tray.fresh.contains(photo), order: at,
                                image: failed(photo) ? model.negative(photo) : model.edited(photo),
                                number: tokens(tray.lightOff ? .text : nil), tokens: tokens
                            )
                            .id("\(photo) \(failed(photo))")
                        }
                    }
                    .padding(.top, Scale.Space.s)
                    .overlay(alignment: .top) {
                        Capsule().fill(tokens(Matter.peg)).frame(width: 6, height: Scale.Space.l)
                    }
                    .padding(.bottom, Scale.Space.l)
                    .frame(maxWidth: 92)
            }
        }
        .frame(maxWidth: .infinity)
        .background(alignment: .top) {
            Rectangle().fill(tokens(Matter.cord)).frame(height: 2)
                .padding(.top, Scale.Space.xs).padding(.horizontal, -Scale.Space.l)
        }
    }

    private func failed(_ i: Int) -> Bool { if case .failed = tray.outcomes[i] { true } else { false } }
}

extension Tokens {
    /// The words in the room, which is dark under the red light in every theme.
    fileprivate func callAsFunction(_ token: Token?) -> Color { token.map { self($0) } ?? self(Matter.roomText) }
}

/// A picture on photo paper, or the paper alone while there is no picture of it.
private struct Paper: View {
    let image: NSImage?
    var negative = false
    let edge: CGFloat
    let tokens: Tokens

    var body: some View {
        ZStack {
            if let image {
                let photo = Image(nsImage: image).resizable().aspectRatio(contentMode: .fit)
                // The orange mask of colour film.
                if negative { photo.colorInvert().colorMultiply(tokens(Matter.peg)) } else { photo }
            } else {
                Rectangle().fill(tokens(negative ? Matter.film : .paper)).aspectRatio(3 / 2, contentMode: .fit)
            }
        }
        .padding(edge)
        .background(tokens(Matter.paper))
    }
}

/// A print on its peg. It swings a little when it is hung, after its neighbour.
private struct HungPrint: View {
    let photo: Int
    let failed: Bool
    let swings: Bool
    let order: Int
    let image: NSImage?
    let number: Color
    let tokens: Tokens
    @State private var hung = false
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let still = hung || !swings || policy.settings.reduceMotion
        VStack(spacing: Scale.Space.xs) {
            Paper(image: image, negative: failed, edge: 3, tokens: tokens)
                .compositingGroup()
                .shadow(color: .black.opacity(0.35), radius: 2, y: 2)
                .overlay(alignment: .bottom) {
                    if failed {
                        Text("Not saved").font(.scale(.caption)).fontWeight(.semibold)
                            .foregroundStyle(tokens(Matter.paperWarning))
                            .padding(.horizontal, Scale.Space.xs)
                            .background(tokens(Matter.paper))
                            .fixedSize()
                    }
                }
            Text(verbatim: "\(photo + 1)").font(.scale(.caption)).monospacedDigit().foregroundStyle(number).fixedSize()
        }
        .rotationEffect(.degrees(still ? 0 : 4), anchor: .top)
        .offset(y: still ? 0 : Scale.Space.xl)
        .opacity(still ? 1 : 0)
        .onAppear { if swings { policy.withMotion(.hang, delay: Double(order) * 0.04) { hung = true } } }
    }
}

/// The tray itself. Its red light fades where an edit appears.
private struct TrayBasin: View {
    let model: ExportModel
    let tray: ExportTray
    let inSight: Bool
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy
    private static let bath = CGSize(width: 252, height: 168)

    private var moves: Bool { tray.running && inSight && !policy.settings.reduceMotion }

    var body: some View {
        // Asleep it draws four times a second: the export needs the computer more (S15-E19).
        TimelineView(AnimationTimelineSchedule(minimumInterval: tray.asleep ? 1 / 4 : 1 / 30, paused: !moves)) { context in
            let now = context.date.timeIntervalSinceReferenceDate
            // A rock that starts level when the tray falls asleep, slow enough for steps of a quarter second.
            let rock = moves ? tray.asleepSince.map { sin((ExportModel.now - $0) * .pi / 6) } ?? 0 : 0
            sheets
                .frame(width: Self.bath.width, height: Self.bath.height)
                .padding(Scale.Space.l)
                .background { basin }
                .overlay { light(sway: sin(now * .pi / 2.4)) }
                .overlay(alignment: .bottom) { more }
                .overlay {
                    shape.fill(.black).opacity(tray.asleep ? 0.38 : 0).motion(.large, value: tray.asleep)
                }
                .rotationEffect(.degrees(rock * 1.6))
                .offset(x: rock * 3)
                .motion(.large, value: tray.asleep)
        }
    }

    private var shape: some Shape { .rect(cornerRadius: Scale.Radius.large) }

    /// Without the red light the tray is plain white enamel.
    private var basin: some View {
        shape.fill(tokens(tray.lightOff ? Matter.milk : .tray))
            .overlay { shape.stroke(tokens(tray.lightOff ? Matter.paper : .trayRim), lineWidth: 5) }
            .shadow(color: .black.opacity(tray.lightOff ? 0.15 : 0.4), radius: Scale.Space.s, y: Scale.Space.xs)
            .motion(.large, value: tray.lightOff)
    }

    private func light(sway: Double) -> some View {
        let red = tokens(Matter.safelight)
        return shape
            .fill(
                LinearGradient(
                    colors: [red.opacity(0.4), red.opacity(0.2), red.opacity(0.4)],
                    startPoint: UnitPoint(x: sway * 0.5 - 0.3, y: 0), endPoint: UnitPoint(x: sway * 0.5 + 1.3, y: 1))
            )
            .blendMode(.multiply)
            .opacity(tray.lightOff || developing ? 0 : 1)
            .motion(.develop, value: developing)
            .allowsHitTesting(false)
    }

    private var developing: Bool { tray.tray.contains(where: isPrint) }
    private func isPrint(_ i: Int) -> Bool { tray.turning.contains(i) && tray.outcomes[i] == .saved }

    @ViewBuilder private var sheets: some View {
        if tray.tray.count == 1, let photo = tray.tray.first {
            sheet(photo, edge: 6)
        } else {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Scale.Space.s), count: 3), spacing: Scale.Space.s) {
                ForEach(tray.tray, id: \.self) { photo in
                    sheet(photo, edge: 3).frame(height: 68)
                }
            }
        }
    }

    private func sheet(_ photo: Int, edge: CGFloat) -> some View {
        let done = isPrint(photo)
        return ZStack {
            Paper(image: model.negative(photo), negative: true, edge: edge, tokens: tokens).opacity(done ? 0 : 1)
            Paper(image: model.edited(photo), edge: edge, tokens: tokens).opacity(done ? 1 : 0)
        }
        .compositingGroup()
        .shadow(color: .black.opacity(0.3), radius: 2, y: 1)
        .motion(.develop, value: done)
        .id(photo)
    }

    @ViewBuilder private var more: some View {
        if tray.more > 0 {
            Text(verbatim: "and \(tray.more) more").font(.scale(.label)).monospacedDigit()
                .foregroundStyle(tokens(Matter.paperWarning))
                .padding(.horizontal, Scale.Space.s)
                .background(tokens(Matter.paper), in: .capsule)
                .padding(.bottom, Scale.Space.xs)
        }
    }
}
