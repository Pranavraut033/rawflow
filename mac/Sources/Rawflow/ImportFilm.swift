// SPDX-License-Identifier: GPL-3.0-or-later
// The photos of one import with the small pictures the page shows of them. Only what is on screen is loaded, four at a
// time, and dropped when it leaves. It lives in `CardModel`, so an import goes on while another view is open.
import AppKit
import ImageIO
import Observation
import RawflowKit
import RawflowProtocol

@MainActor
@Observable
final class ImportFilm {
    struct Print {
        let file: String
        let photo: CGImage
        let negative: CGImage
    }

    var reel: ImportReel
    /// The strip held against the light (a cupboard piece). Here, because Esc is then not the window's Back.
    var lit: Int?
    private(set) var prints: [Int: Print] = [:]
    /// The pieces on screen, by their first photo.
    @ObservationIgnored private var shown: [Int: Range<Int>] = [:]
    @ObservationIgnored private var asked: Set<Int> = []
    @ObservationIgnored private var loading = 0
    @ObservationIgnored private let app: AppModel

    init(app: AppModel, reel: ImportReel) {
        self.app = app
        self.reel = reel
    }

    func show(_ frames: Range<Int>) {
        shown[frames.lowerBound] = frames
        load()
    }

    func hide(_ frames: Range<Int>) {
        shown[frames.lowerBound] = nil
        for i in frames {
            prints[i] = nil
            asked.remove(i)
        }
    }

    /// A photo the engine has not named has no picture: a guess could show another photo.
    private func load() {
        while loading < 4, let client = app.client,
            let i = shown.values.joined().first(where: { !asked.contains($0) && reel.frames.indices.contains($0) && reel.frames[$0].path != nil }),
            let path = reel.frames[i].path
        {
            asked.insert(i)
            loading += 1
            Task {
                let file = try? await client.libraryThumbnail(ThumbnailReq(key: .pending(path), kind: .base))
                let made = await Task.detached { file.flatMap(Self.print) }.value
                loading -= 1
                if let made, shown.values.contains(where: { $0.contains(i) }) { prints[i] = made }
                load()
            }
        }
    }

    /// The thumbnail filling a 3:2 frame, and its negative.
    nonisolated private static func print(_ file: String) -> Print? {
        let box = CGRect(x: 0, y: 0, width: 288, height: 192)
        guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: file) as CFURL, nil),
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil), let space = CGColorSpace(name: CGColorSpace.sRGB),
            let ctx = CGContext(
                data: nil, width: Int(box.width), height: Int(box.height), bitsPerComponent: 8, bytesPerRow: 0, space: space,
                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else { return nil }
        let (w, h) = (CGFloat(image.width), CGFloat(image.height))
        let k = max(box.width / w, box.height / h)
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(x: (box.width - w * k) / 2, y: (box.height - h * k) / 2, width: w * k, height: h * k))
        guard let photo = ctx.makeImage() else { return nil }
        ctx.setBlendMode(.difference)
        ctx.setFillColor(gray: 1, alpha: 1)
        ctx.fill(box)
        guard let negative = ctx.makeImage() else { return nil }
        return Print(file: file, photo: photo, negative: negative)
    }
}
