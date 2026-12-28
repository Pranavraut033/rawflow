// SPDX-License-Identifier: GPL-3.0-or-later
// The copying as film (S15 §5.2): strips in a drying cupboard, or sheets on a light table. A photo is dark on the card,
// milky once gone through and clear once the report says its copy is checked. The words above it tell the same without it.
import RawflowKit
import SwiftUI

struct ImportScene: View {
    let film: ImportFilm
    let style: ImportStyle
    let running: Bool
    let tokens: Tokens

    var body: some View {
        // Another style starts its own rail; the photos and what is known of them stay in `film`.
        ImportRail(film: film, style: style, running: running, tokens: tokens).id(style)
    }
}

private struct ImportRail: View {
    @Bindable var film: ImportFilm
    let style: ImportStyle
    let running: Bool
    let tokens: Tokens
    @State private var position: ScrollPosition
    /// The view goes along with the copying.
    @State private var following = true
    @State private var visible: [Int] = []
    /// The photo the keyboard is on.
    @State private var current = 0
    /// The photo under the light table's glass.
    @State private var under: Int?
    @State private var width: CGFloat = 0
    /// The light goes across: a click started it, and nothing moves for Reduce Motion.
    @State private var sweeps = false
    @FocusState private var focused: Bool
    @Environment(\.uiPolicy) private var policy

    init(film: ImportFilm, style: ImportStyle, running: Bool, tokens: Tokens) {
        self.film = film
        self.style = style
        self.running = running
        self.tokens = tokens
        let at = running ? film.reel.pieces(of: Self.size(style)).firstIndex { $0.frames.contains(film.reel.read) } ?? 0 : 0
        _position = State(initialValue: ScrollPosition(id: at, anchor: at == 0 ? .leading : .center))
    }

    private static func size(_ style: ImportStyle) -> Int { style == .cupboard ? CupboardStrip.photos : TableSheet.photos }

    private var pieces: [ImportReel.Piece] { film.reel.pieces(of: Self.size(style)) }

    var body: some View {
        // One reading for the whole pass: a tile made later must not look up its photos in a reel that was laid out anew.
        let reel = film.reel
        let pieces = pieces
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            days(pieces, reel)
            rail(pieces, reel)
            legend
        }
        .onChange(of: film.reel.read) { follow(pieces) }
        .onChange(of: film.reel.frames.count) { (film.lit, current, under) = (nil, 0, nil) }
        .onDisappear { film.lit = nil }
    }

    // MARK: Days

    private func days(_ pieces: [ImportReel.Piece], _ reel: ImportReel) -> some View {
        let first = visible.min().flatMap { pieces.indices.contains($0) ? pieces[$0].day : nil }
        return HStack(spacing: Scale.Space.m) {
            ScrollView(.horizontal) {
                HStack(spacing: Scale.Space.s) {
                    ForEach(Array(reel.days.enumerated()), id: \.offset) { i, day in
                        Button { jump(to: pieces.first { $0.day == i }) } label: {
                            HStack(spacing: Scale.Space.s) {
                                Text(verbatim: day.title).fontWeight(.semibold).frame(maxWidth: 200)
                                Text(verbatim: reel.count(day.frames)).monospacedDigit()
                            }
                            .fixedSize()
                        }
                        .kitButton(.chip(on: first == i), tokens)
                        .help(Text(verbatim: day.when.isEmpty ? day.title : "\(day.title), \(day.when)"))
                        .accessibilityAddTraits(first == i ? .isSelected : [])
                    }
                }
                .padding(2)
            }
            .scrollIndicators(.never)
            Button("Back to the copying") {
                following = true
                follow(pieces, again: true)
            }
            .kitButton(.secondary, tokens)
            .opacity(away ? 1 : 0)
            .disabled(!away)
            .accessibilityHidden(!away)
        }
    }

    private var away: Bool { running && !following }

    // MARK: Rail

    private func rail(_ pieces: [ImportReel.Piece], _ reel: ImportReel) -> some View {
        ScrollView(.horizontal) {
            LazyHStack(alignment: .top, spacing: style == .cupboard ? Scale.Space.xl : Scale.Space.l) {
                ForEach(pieces) { piece in
                    tile(piece, reel)
                }
            }
            .scrollTargetLayout()
            .padding(.horizontal, Scale.Space.xl)
            .frame(height: ImportRailSize.height, alignment: .top)
        }
        .scrollPosition($position)
        .onChange(of: position.isPositionedByUser) { if position.isPositionedByUser { following = false } }
        .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.2) { visible = $0 }
        .frame(height: ImportRailSize.height)
        .background { if style == .cupboard { CupboardRoom(tokens: tokens) } else { TableGlass(tokens: tokens) } }
        .overlay {
            if style == .cupboard, let lit = film.lit, pieces.indices.contains(lit) {
                HeldStrip(film: film, reel: reel, frames: pieces[lit].frames, width: width, sweeps: sweeps, tokens: tokens) { light(nil) }
                    .id(lit)
                    .transition(startedByPointer ? policy.fade : .identity)
            }
        }
        .clipShape(.rect(cornerRadius: Scale.Radius.medium))
        .overlay { FocusRingShape(on: focused, tokens: tokens, cornerRadius: Scale.Radius.medium, outset: 2) }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .focusable()
        .focused($focused)
        .focusEffectDisabled()
        .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow]) { move($0.key, pieces) }
        .onKeyPress(keys: [.return, .space]) { press in
            guard style == .cupboard, pieces.indices.contains(piece(of: current)) else { return .ignored }
            if press.phase == .down {
                come(pieces)
                light(film.lit == nil ? piece(of: current) : nil)
            }
            return .handled
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(style == .cupboard ? "The photos, in strips of film" : "The photos, on a light table")
    }

    private func tile(_ piece: ImportReel.Piece, _ reel: ImportReel) -> some View {
        let named = reel.frames[piece.frames].count { $0.path != nil }
        return picture(piece, reel)
            .overlay(alignment: .bottomLeading) { if piece.startsDay { tag(reel.days[piece.day].title) } }
            .padding(.leading, piece.startsDay && piece.id > 0 ? Scale.Space.xl : 0)
            .onAppear { film.show(piece.frames) }
            .onDisappear { film.hide(piece.frames) }
            .onChange(of: piece.frames) { old, new in
                film.hide(old)
                film.show(new)
            }
            // A picture can be asked for once the engine has named the photo.
            .onChange(of: named) { film.show(piece.frames) }
    }

    @ViewBuilder private func picture(_ piece: ImportReel.Piece, _ reel: ImportReel) -> some View {
        let frames = reel.frames[piece.frames]
        let prints = film.prints.filter { piece.frames.contains($0.key) }
        let marked = focused && self.piece(of: current) == piece.id
        if style == .cupboard {
            Button {
                (current, focused) = (piece.frames.lowerBound, true)
                light(piece.id)
            } label: {
                CupboardStrip(
                    first: piece.frames.lowerBound, frames: Array(frames), prints: prints, marked: marked,
                    working: running, tokens: tokens)
            }
            .kitButton(.tile, tokens)
            .opacity(film.lit == piece.id ? 0 : 1)
            .accessibilityLabel(Text(verbatim: "Photos \(piece.frames.lowerBound + 1) to \(piece.frames.upperBound), \(reel.count(piece.frames))"))
            .accessibilityHint("Holds the strip against the light")
        } else {
            TableSheet(
                first: piece.frames.lowerBound, frames: Array(frames), prints: prints,
                marked: marked ? current : nil, tokens: tokens, under: $under)
            .zIndex(under.map(piece.frames.contains) == true ? 1 : 0)
            .accessibilityElement()
            .accessibilityLabel(Text(verbatim: "Photos \(piece.frames.lowerBound + 1) to \(piece.frames.upperBound), \(reel.count(piece.frames))"))
        }
    }

    /// Paper with the trip's name, at its first strip.
    private func tag(_ title: String) -> some View {
        Text(verbatim: title)
            .font(.scale(.label)).fontWeight(.semibold).lineLimit(1).truncationMode(.middle)
            .foregroundStyle(tokens(Matter.cupboardDeep))
            .padding(.horizontal, Scale.Space.s)
            .frame(maxWidth: CupboardStrip.size.width, minHeight: UIPolicy.minimumTarget, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .background(tokens(Matter.paper), in: .rect(cornerRadius: Scale.Radius.small))
            .padding(.bottom, Scale.Space.xs)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    // MARK: Words

    private var legend: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.l) {
                key(Matter.film, "Dark: still on the card")
                key(Matter.milk, "Milky: read, not confirmed yet")
                key(Matter.lamp, "Clear, with a tick: copied and checked")
            }
            Text(verbatim: said).lineLimit(1).truncationMode(.middle).frame(height: UIPolicy.minimumTarget)
        }
        .font(.scale(.label))
        .muted(tokens)
    }

    private func key(_ colour: Matter, _ words: String) -> some View {
        HStack(spacing: Scale.Space.xs) {
            Rectangle().fill(tokens(colour)).frame(width: 18, height: 12)
                .overlay { Rectangle().strokeBorder(tokens(.muted)) }
                .accessibilityHidden(true)
            Text(verbatim: words)
        }
        .lineLimit(1)
    }

    private var said: String {
        if style == .lightTable, let i = under ?? (focused ? current : nil), film.reel.frames.indices.contains(i) {
            return film.reel.words(i)
        }
        return style == .cupboard
            ? "Click a strip to hold it against the light. With the keyboard: arrows, then Return."
            : "Point at a photo to see it larger, or use the arrow keys."
    }

    // MARK: Moving

    private func piece(of frame: Int) -> Int { pieces.firstIndex { $0.frames.contains(frame) } ?? 0 }

    private func follow(_ pieces: [ImportReel.Piece], again: Bool = false) {
        guard following, film.lit == nil, running,
            let to = pieces.first(where: { $0.frames.contains(film.reel.read) }) ?? pieces.last
        else { return }
        // Without movement the view turns a page at a time.
        if !again, policy.settings.reduceMotion ? visible.contains(to.id) : position.viewID(type: Int.self) == to.id { return }
        policy.withMotion(.large) { position.scrollTo(id: to.id, anchor: .center) }
    }

    private func jump(to piece: ImportReel.Piece?) {
        guard let piece else { return }
        following = false
        light(nil)
        current = piece.frames.lowerBound
        policy.easeIfClicked(.large) { position.scrollTo(id: piece.id, anchor: .leading) }
    }

    /// The keyboard starts from what is on screen: the copying or a scroll may have left its photo behind.
    private func come(_ pieces: [ImportReel.Piece]) {
        guard film.lit == nil, let first = visible.min(), pieces.indices.contains(first), !visible.contains(piece(of: current))
        else { return }
        current = pieces[first].frames.lowerBound
    }

    /// A strip a press in the cupboard; on the table a photo, or six for up and down.
    private func move(_ key: KeyEquivalent, _ pieces: [ImportReel.Piece]) -> KeyPress.Result {
        guard !pieces.isEmpty else { return .ignored }
        come(pieces)
        let step = key == .leftArrow || key == .upArrow ? -1 : 1
        if style == .cupboard {
            guard key == .leftArrow || key == .rightArrow else { return .ignored }
            let to = min(max(piece(of: current) + step, 0), pieces.count - 1)
            current = pieces[to].frames.lowerBound
            if film.lit != nil { light(to) }
        } else {
            under = nil
            let row = key == .upArrow || key == .downArrow ? TableSheet.across : 1
            current = min(max(current + step * row, 0), film.reel.frames.count - 1)
        }
        following = false
        position.scrollTo(id: piece(of: current), anchor: .center)
        return .handled
    }

    private func light(_ piece: Int?) {
        guard film.lit != piece else { return }
        sweeps = startedByPointer && !policy.settings.reduceMotion
        policy.easeIfClicked(piece == nil ? .exit : .standard) { film.lit = piece }
        if piece == nil { follow(pieces) }
    }
}
