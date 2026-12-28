// SPDX-License-Identifier: GPL-3.0-or-later
// A strip of the drying cupboard held against a light (S15 §5.2): the room goes dark, the light crosses in a second and
// each negative turns into its photo as it passes. A photo that is not checked stays dark or milky.
import RawflowKit
import SwiftUI

struct HeldStrip: View {
    let film: ImportFilm
    let reel: ImportReel
    let frames: Range<Int>
    /// The rail's width.
    let width: CGFloat
    let sweeps: Bool
    let tokens: Tokens
    let putBack: () -> Void
    @State private var start = Date.now
    @State private var passed = false
    @State private var large: [Int: NSImage] = [:]

    private var files: [Int: String] { film.prints.filter { frames.contains($0.key) }.mapValues(\.file) }

    private var photo: CGSize {
        let w = min(280, (width - Scale.Space.xl * 4) / CGFloat(max(frames.count, CupboardStrip.photos)) - Film.edge * 2)
        return CGSize(width: max(w, 60), height: max(w, 60) / 1.5)
    }

    var body: some View {
        ZStack {
            Rectangle().fill(.black.opacity(0.82)).contentShape(.rect).onTapGesture(perform: putBack)
            VStack(spacing: Scale.Space.xl) {
                Text(verbatim: "Photos \(frames.lowerBound + 1) to \(frames.upperBound), \(reel.count(frames))")
                    .font(.scale(.heading)).monospacedDigit().foregroundStyle(tokens(Matter.filmNumberChosen))
                TimelineView(AnimationTimelineSchedule(minimumInterval: 1 / 60, paused: !sweeps || passed)) { time in
                    let done = !sweeps || passed ? 1 : min(max(time.date.timeIntervalSince(start), 0), 1)
                    strip(lit: false).overlay { strip(lit: true).background { lamp }.mask { front(done) } }
                }
                .onTapGesture(perform: putBack)
                // The room is dark in every theme.
                Button("Put it back", action: putBack)
                    .kitButton(.secondary, Tokens(palette: tokens.palette, variant: .dark))
                    .keyboardShortcut(.cancelAction)
            }
        }
        .task {
            try? await Task.sleep(for: .seconds(1.1))
            if !Task.isCancelled { passed = true }
        }
        .onChange(of: files, initial: true) { large = files.compactMapValues(NSImage.init(contentsOfFile:)) }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
    }

    private var lamp: some View {
        RoundedRectangle(cornerRadius: Scale.Radius.medium).fill(tokens(Matter.lamp)).padding(-Scale.Space.m)
    }

    /// Where the light has been: it reaches past the strip by the lamp's own edge.
    private func front(_ done: Double) -> some View {
        LinearGradient(
            stops: [.init(color: .black, location: done), .init(color: .clear, location: done < 1 ? done + 0.06 : 1.01)],
            startPoint: .leading, endPoint: .trailing)
        .padding(-Scale.Space.m)
    }

    private func strip(lit: Bool) -> some View {
        HStack(spacing: 0) {
            ForEach(frames, id: \.self) { i in
                FilmFrame(number: String(i + 1), tokens: tokens) {
                    picture(i, lit: lit).frame(width: photo.width, height: photo.height)
                }
                .overlay(alignment: .bottomTrailing) {
                    if reel.frames[i].state.safe {
                        Image(systemName: "checkmark").font(.scale(.caption)).foregroundStyle(tokens(Matter.filmNumber))
                            .padding(.horizontal, Scale.Space.xs).background(tokens(Matter.film))
                            .frame(height: Film.below - 2).padding(.trailing, Film.edge)
                    }
                }
                .help(Text(verbatim: reel.words(i)))
                .accessibilityElement()
                .accessibilityLabel(Text(verbatim: reel.words(i)))
                .accessibilityHidden(!lit)
            }
        }
    }

    @ViewBuilder private func picture(_ i: Int, lit: Bool) -> some View {
        let image = large[i].map { Image(nsImage: $0).resizable().scaledToFit() }
        switch reel.frames[i].state {
        case .waiting:
            Rectangle().fill(.black).overlay { image.opacity(0.22) }
        case .copied:
            Rectangle().fill(tokens(Matter.milk))
                .overlay { image.opacity(0.2) }
        case .checked, .already:
            if let image {
                Rectangle().fill(.black).overlay { if lit { image } else { image.colorInvert().opacity(0.5) } }
            } else {
                Rectangle().fill(.black)
            }
        case .failed:
            Rectangle().fill(.black).overlay {
                VStack(spacing: Scale.Space.xs) {
                    Image(systemName: "exclamationmark.triangle.fill").font(.scale(.title))
                    Text(verbatim: reel.why(i)).font(.scale(.caption)).multilineTextAlignment(.center)
                }
                .foregroundStyle(tokens(Matter.filmNumberChosen))
                .padding(Scale.Space.xs)
            }
        }
    }
}
