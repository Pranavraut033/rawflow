// SPDX-License-Identifier: GPL-3.0-or-later
// Kit: photos in a row look like a strip of negatives (S15 §5.2a, `design/BRAND.md` "Film strip"), and the colours of real
// things: film, paper, a safelight. Those are the same in every theme, so they are not theme tokens.
import RawflowKit
import SwiftUI

/// What a real thing looks like. Never for text, buttons or panels: those take a `Token`.
enum Matter {
    /// Film is neutral, so it never tints a photo. Black film would hide its own holes on a dark window.
    case film, filmNumber, filmNumberChosen
    /// The mask of a frame whose copy is not checked yet, and the lit glass behind a strip.
    case milk, lamp
    /// Photo paper, the peg and line it hangs on, and the tray.
    case paper, peg, cord, tray, trayRim
    /// The drying cupboard from its lamp to its corners, and the light table's glass with its one pinker tube.
    case cupboard, cupboardDeep, glass, tube
    /// The export room under the red light, from its brightest to its darkest, the light itself, and words in that room.
    case roomNear, roomMid, roomFar, safelight, roomText, paperWarning

    func rgb(dark: Bool) -> [Int] {
        switch self {
        case .film: dark ? [0x33, 0x33, 0x33] : [0x1a, 0x1a, 0x1a]
        case .filmNumber: [0xd0, 0xd0, 0xd0]
        case .filmNumberChosen: [0xff, 0xff, 0xff]
        case .milk: [0xd6, 0xd2, 0xcc]
        case .lamp: [0xff, 0xf6, 0xe2]
        case .paper: [0xff, 0xff, 0xff]
        case .peg: [0xd9, 0xb2, 0x7d]
        case .cord: [0xb9, 0xa4, 0x8c]
        case .tray: [0xe9, 0xd3, 0xd0]
        case .trayRim: [0xf7, 0xe6, 0xe3]
        case .cupboard: [0x7d, 0x66, 0x4e]
        case .cupboardDeep: [0x2b, 0x22, 0x1a]
        case .glass: [0xee, 0xf3, 0xf4]
        case .tube: [0xff, 0xdd, 0xdd]
        case .roomNear: [0x6d, 0x14, 0x20]
        case .roomMid: [0x2a, 0x09, 0x0e]
        case .roomFar: [0x15, 0x05, 0x07]
        case .safelight: [0xff, 0x4d, 0x5a]
        case .roomText: [0xf0, 0xdc, 0xd8]
        case .paperWarning: [0x7a, 0x0f, 0x22]
        }
    }
}

extension Tokens {
    func callAsFunction(_ matter: Matter) -> Color { Self.track([matter.rgb(dark: variant != .light)])[0] }
}

/// The measures of a strip. A frame is the photo with its film: `edge` at each side, so two frames that touch have 4 pt.
enum Film {
    static let edge: CGFloat = 2
    static let above: CGFloat = 10
    static let below: CGFloat = 17
    static let hole = CGSize(width: 5, height: 4)
    static let pitch: CGFloat = 11
    /// Between two strips that stand one above the other.
    static let rowGap: CGFloat = 10

    /// The size of a frame round a photo of this size.
    static func frame(_ photo: CGSize) -> CGSize {
        CGSize(width: photo.width + edge * 2, height: photo.height + above + below)
    }
}

/// The film of one frame with its holes cut out, so they show what lies behind. Fill it with the even-odd rule.
struct FilmShape: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path(rect)
        // A whole number of holes, so they go on evenly over the join of two frames.
        let count = max(1, Int((rect.width / Film.pitch).rounded()))
        let pitch = rect.width / CGFloat(count)
        for i in 0..<count {
            let x = rect.minX + (CGFloat(i) + 0.5) * pitch - Film.hole.width / 2
            for y in [rect.minY + 3, rect.maxY - 3 - Film.hole.height] {
                path.addRoundedRect(in: CGRect(origin: CGPoint(x: x, y: y), size: Film.hole), cornerSize: CGSize(width: 1, height: 1))
            }
        }
        return path
    }
}

/// A photo as one frame of a strip: frames touch, the number stands on the lower edge, and a chosen photo has the accent
/// outline and a white, bold number. The film never moves for decoration.
struct FilmFrame<Photo: View>: View {
    var number: String?
    var chosen = false
    /// One of several chosen, but not the open one.
    var alsoChosen = false
    let tokens: Tokens
    @ViewBuilder let photo: Photo

    var body: some View {
        photo
            .clipped()
            .overlay {
                if chosen || alsoChosen {
                    Rectangle().strokeBorder(tokens(.accent), lineWidth: chosen ? 3 : 2).allowsHitTesting(false)
                }
            }
            .padding(EdgeInsets(top: Film.above, leading: Film.edge, bottom: Film.below, trailing: Film.edge))
            .background(FilmShape().fill(tokens(Matter.film), style: FillStyle(eoFill: true)))
            .overlay(alignment: .bottomLeading) {
                if let number {
                    Text(verbatim: number)
                        .font(.scale(.caption)).fontWeight(chosen ? .semibold : .regular).monospacedDigit()
                        .foregroundStyle(tokens(chosen || alsoChosen ? Matter.filmNumberChosen : .filmNumber))
                        .lineLimit(1)
                        .padding(.horizontal, Scale.Space.xs)
                        // Film behind it, so no hole cuts a digit.
                        .background(tokens(Matter.film))
                        .frame(height: Film.below - 2)
                        .padding(.leading, Film.edge)
                }
            }
    }
}
