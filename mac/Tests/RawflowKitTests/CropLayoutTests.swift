// SPDX-License-Identifier: GPL-3.0-or-later
import CoreGraphics
import Testing

@testable import RawflowKit

@Test
func crop_layout_photo_is_inscribed_times_the_fitted_size() {
    let size = CGSize(width: 400, height: 200)
    #expect(CropLayout.photo(inscribed: [0.25, 0.1, 0.5, 0.8], in: size) == CGRect(x: 100, y: 20, width: 200, height: 160))
    #expect(CropLayout.photo(inscribed: [0, 0, 1, 1], in: size) == CGRect(origin: .zero, size: size))
    #expect(CropLayout.photo(inscribed: [], in: size) == CGRect(origin: .zero, size: size))
}

@Test
func crop_layout_kept_is_the_crop_inside_the_photo() {
    let photo = CGRect(x: 100, y: 20, width: 200, height: 160)
    #expect(CropLayout.kept(crop: [0.5, 0.25, 0.5, 0.5], in: photo) == CGRect(x: 200, y: 60, width: 100, height: 80))
    #expect(CropLayout.kept(crop: [0, 0, 1, 1], in: photo) == photo)
    #expect(CropLayout.kept(crop: [0.5], in: photo) == photo)
}
