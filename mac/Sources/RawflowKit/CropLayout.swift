// SPDX-License-Identifier: GPL-3.0-or-later
// Where the turned photo and the kept frame sit in the fitted preview while Crop or Level shows the whole picture
// (geometry-v2 plan §5.2). Rect maths on numbers the core gave (`CropFrame.inscribed`, the crop); no photo logic.
import CoreGraphics

public enum CropLayout {
    /// The turned photo inside the fitted frame of size `size` (origin 0, 0): `inscribed` = [x, y, w, h] as fractions
    /// of that frame. Anything but four numbers is the whole frame.
    public static func photo(inscribed: [Double], in size: CGSize) -> CGRect {
        scaled(inscribed, in: CGRect(origin: .zero, size: size))
    }

    /// The kept frame inside `photo`: `crop` = [x, y, w, h] as fractions of the photo. Anything but four numbers is
    /// the whole photo.
    public static func kept(crop: [Double], in photo: CGRect) -> CGRect {
        scaled(crop, in: photo)
    }

    private static func scaled(_ r: [Double], in rect: CGRect) -> CGRect {
        guard r.count == 4 else { return rect }
        return CGRect(
            x: rect.minX + r[0] * rect.width, y: rect.minY + r[1] * rect.height, width: r[2] * rect.width,
            height: r[3] * rect.height)
    }
}
