// SPDX-License-Identifier: GPL-3.0-or-later
// What hangs in the drying cupboard and lies on the light table: a strip, a sheet and the room round each. One Canvas a
// piece, so only the pieces on screen are drawn, and a strip that stirs is turned, not drawn again.
import RawflowKit
import SwiftUI

/// Draws one photo the way its state looks on film.
@MainActor
private struct FrameInk {
    let tokens: Tokens
    let negative: Bool

    func draw(_ frame: ImportReel.Frame, _ print: ImportFilm.Print?, in rect: CGRect, _ ctx: GraphicsContext) {
        let picture = print.map { Image(decorative: negative ? $0.negative : $0.photo, scale: 2) }
        switch frame.state {
        case .waiting:
            // Just enough of the photo to know it by.
            if let picture { ctx.draw(picture, in: rect) }
            ctx.fill(Path(rect), with: .color(.black.opacity(picture == nil ? 0.5 : 0.78)))
        case .copied:
            if let picture { ctx.draw(picture, in: rect) }
            ctx.fill(Path(rect), with: .color(tokens(Matter.milk).opacity(picture == nil ? 1 : 0.8)))
        case .checked, .already:
            // Without its picture (the card is out) a plain dark frame: the tick by its number says that it is safe.
            if let picture { ctx.draw(picture, in: rect) } else { ctx.fill(Path(rect), with: .color(.black.opacity(0.5))) }
        case .failed:
            ctx.fill(Path(rect), with: .color(.black.opacity(0.5)))
            let mark = Text("\(Image(systemName: "exclamationmark.triangle.fill"))").font(.scale(.title))
                .foregroundStyle(tokens(Matter.filmNumberChosen))
            ctx.draw(mark, at: CGPoint(x: rect.midX, y: rect.midY))
        }
    }

    /// The number on the edge, with film behind it so no hole cuts a digit, and a tick once it is safe.
    func number(_ i: Int, _ frame: ImportReel.Frame, at point: CGPoint, _ ctx: GraphicsContext) {
        let n = String(i + 1)
        let words = frame.state.safe ? Text("\(n) \(Image(systemName: "checkmark"))") : Text(verbatim: n)
        let text = ctx.resolve(words.font(.scale(.caption)).foregroundStyle(tokens(Matter.filmNumber)))
        let size = text.measure(in: CGSize(width: 200, height: 40))
        let box = CGRect(x: point.x, y: point.y - size.height / 2, width: size.width + 6, height: size.height)
        ctx.fill(Path(box), with: .color(tokens(Matter.film)))
        ctx.draw(text, at: CGPoint(x: box.midX, y: box.midY))
    }
}

/// Up to five negatives on end, hung from a peg.
struct CupboardStrip: View {
    static let photos = 5
    static let photo = CGSize(width: 108, height: 72)
    static let rail: CGFloat = 26
    private static let top: CGFloat = 40
    private static let step = photo.height + Film.edge * 2
    /// Its film stands on end: the edges with the holes are at the sides.
    static let size = CGSize(
        width: photo.width + Film.above + Film.below, height: ImportRailSize.height - Scale.Space.l)

    let first: Int
    let frames: [ImportReel.Frame]
    let prints: [Int: ImportFilm.Print]
    /// The keyboard is on it.
    let marked: Bool
    let working: Bool
    let tokens: Tokens
    /// When the work last began or ended: the strips come to life and to rest within a second.
    @State private var turned = Date.distantPast
    @State private var atRest = true
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        let hung = strip
        return TimelineView(
            AnimationTimelineSchedule(minimumInterval: 1 / 30, paused: atRest || policy.settings.reduceMotion)
        ) { time in
            hung.rotationEffect(.degrees(sway(time.date)), anchor: UnitPoint(x: 0.5, y: Self.rail / Self.size.height))
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .contentShape(.rect)
        .onChange(of: working, initial: true) { old, new in if old != new || new { turned = .now } }
        .task(id: working) {
            if working { return atRest = false }
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled { atRest = true }
        }
    }

    private func sway(_ now: Date) -> Double {
        guard !policy.settings.reduceMotion, !atRest else { return 0 }
        let since = min(max(now.timeIntervalSince(turned), 0), 1)
        let (t, own) = (now.timeIntervalSinceReferenceDate, Double(first))
        return (working ? since : 1 - since) * (0.9 * sin(t * 1.7 + own * 0.4) + 0.5 * sin(t * 0.9 + own * 1.3))
    }

    private var strip: some View {
        Canvas { ctx, size in
            let ink = FrameInk(tokens: tokens, negative: true)
            let length = CGFloat(frames.count) * Self.step
            // The kit's film lies down; here x and y change places.
            let shape = FilmShape().path(in: CGRect(x: 0, y: 0, width: length, height: size.width))
                .applying(CGAffineTransform(a: 0, b: 1, c: 1, d: 0, tx: 0, ty: Self.top))
            ctx.fill(shape.offsetBy(dx: 5, dy: 6), with: .color(.black.opacity(0.3)), style: FillStyle(eoFill: true))
            ctx.fill(shape, with: .color(tokens(Matter.film)), style: FillStyle(eoFill: true))
            for (j, frame) in frames.enumerated() {
                let y = Self.top + CGFloat(j) * Self.step + Film.edge
                ink.draw(frame, prints[first + j], in: CGRect(origin: CGPoint(x: Film.above, y: y), size: Self.photo), ctx)
                var edge = ctx
                edge.translateBy(x: size.width - Film.below / 2, y: y)
                edge.rotate(by: .degrees(90))
                ink.number(first + j, frame, at: .zero, edge)
            }
            for (y, w) in [(Self.rail - 6, 26.0), (Self.top + length - 2, 44.0)] {
                let peg = CGRect(x: (size.width - w) / 2, y: y, width: w, height: y < Self.top ? 18 : 10)
                ctx.fill(Path(roundedRect: peg, cornerRadius: Scale.Radius.small), with: .color(tokens(Matter.peg)))
            }
            if marked {
                let edge = CGRect(x: 1, y: Self.top + 1, width: size.width - 2, height: length - 2)
                ctx.stroke(Path(edge), with: .color(tokens(Matter.filmNumberChosen)), lineWidth: 3)
            }
        }
    }
}

/// Up to six strips of six, as positives, with a glass over the photo pointed at.
struct TableSheet: View {
    static let across = 6
    static let photos = 36
    static let photo = CGSize(width: 66, height: 44)
    private static let frame = Film.frame(photo)
    private static let top: CGFloat = 8
    private static let glass: CGFloat = 200

    let first: Int
    let frames: [ImportReel.Frame]
    let prints: [Int: ImportFilm.Print]
    /// The photo the keyboard is on, when it is one of these.
    let marked: Int?
    let tokens: Tokens
    @Binding var under: Int?
    @State private var pointer: CGPoint?

    var body: some View {
        let width = CGFloat(min(frames.count, Self.across)) * Self.frame.width
        let looked = pointer ?? marked.map { Self.spot($0 - first).applying(.init(translationX: Self.frame.width / 2, y: Self.frame.height / 2)) }
        sheet(nil)
            .frame(width: width, height: ImportRailSize.height - Scale.Space.l)
            .contentShape(.rect)
            .onContinuousHover { phase in
                switch phase {
                case .active(let at):
                    pointer = at
                    under = photo(at: at)
                case .ended:
                    pointer = nil
                    under = nil
                }
            }
            .overlay(alignment: .topLeading) {
                if let looked, photo(at: looked) != nil {
                    sheet(looked)
                        .frame(width: Self.glass, height: Self.glass)
                        .background(tokens(Matter.glass))
                        .clipShape(.circle)
                        .overlay { Circle().strokeBorder(tokens(Matter.film), lineWidth: 6) }
                        .shadow(radius: Scale.Space.m, y: Scale.Space.s)
                        // Never above the table's edge, where it would be cut.
                        .offset(x: looked.x - Self.glass / 2, y: max(Scale.Space.xs, looked.y - Self.glass / 2))
                        .allowsHitTesting(false)
                }
            }
    }

    private static func spot(_ j: Int) -> CGPoint {
        CGPoint(
            x: CGFloat(j % across) * frame.width, y: top + CGFloat(j / across) * (frame.height + Scale.Space.xs))
    }

    private func photo(at p: CGPoint) -> Int? {
        frames.indices.first { CGRect(origin: Self.spot($0), size: Self.frame).contains(p) }.map { first + $0 }
    }

    /// The whole sheet, or what a glass over `centre` shows of it.
    private func sheet(_ centre: CGPoint?) -> some View {
        Canvas { ctx, size in
            let ink = FrameInk(tokens: tokens, negative: false)
            if let centre {
                ctx.translateBy(x: size.width / 2, y: size.height / 2)
                ctx.scaleBy(x: 2.2, y: 2.2)
                ctx.translateBy(x: -centre.x, y: -centre.y)
            }
            for (j, frame) in frames.enumerated() {
                let at = Self.spot(j)
                let box = CGRect(origin: at, size: Self.frame)
                ctx.fill(FilmShape().path(in: box), with: .color(tokens(Matter.film)), style: FillStyle(eoFill: true))
                let photo = CGRect(origin: CGPoint(x: at.x + Film.edge, y: at.y + Film.above), size: Self.photo)
                ink.draw(frame, prints[first + j], in: photo, ctx)
                ink.number(first + j, frame, at: CGPoint(x: at.x + Film.edge, y: box.maxY - Film.below / 2), ctx)
                if marked == first + j { ctx.stroke(Path(photo), with: .color(tokens(.accent)), lineWidth: 3) }
            }
        }
    }
}

enum ImportRailSize { static let height: CGFloat = 500 }

/// The inside of the cupboard: warm at the lamp, dark in the corners, with the rail the strips hang from.
struct CupboardRoom: View {
    let tokens: Tokens

    var body: some View {
        RadialGradient(
            colors: [tokens(Matter.cupboard), tokens(Matter.cupboardDeep)], center: UnitPoint(x: 0.7, y: 0),
            startRadius: 0, endRadius: 900)
        .overlay(alignment: .top) {
            Rectangle().fill(tokens(Matter.filmNumber)).frame(height: 5).padding(.top, CupboardStrip.rail)
        }
    }
}

/// Lit glass over six tubes, one of them a little pinker.
struct TableGlass: View {
    let tokens: Tokens

    var body: some View {
        VStack(spacing: 0) {
            ForEach(0..<6, id: \.self) { i in
                LinearGradient(
                    colors: [tokens(Matter.glass), tokens(i == 3 ? Matter.tube : .paper), tokens(Matter.glass)],
                    startPoint: .top, endPoint: .bottom)
            }
        }
    }
}
