// SPDX-License-Identifier: GPL-3.0-or-later
// The top of the Fine-tune tab: preset info, histogram, clipping switches and camera settings.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Histogram
import struct RawflowProtocol.Meta
import SwiftUI

/// The preset the values sit over, and its read-only parts (S10 §2.2a info lines). Its own view: it reads the document.
struct PresetInfo: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        if DocPath.get(model.doc, "preset")?.string != nil {
            Text(verbatim: text)
                .font(.scale(.caption))
                .foregroundStyle(tokens(.muted))
                .lineLimit(4, reservesSpace: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .loading(model.fineMeta == nil && (model.opening || model.fineBusy), label: "Reading the preset…") {
                    SkeletonText(tokens: tokens, lines: 3)
                }
                .padding(.horizontal, PanelView.rowPadding)
                .padding(.vertical, Scale.Space.xs)
        }
    }

    private var text: String {
        guard let meta = model.fineMeta, let preset = meta.preset else { return "" }
        if meta.presetMissing { return "This photo's preset is not installed." }
        let name = model.shelves?.shown.first { $0.id == preset }?.name ?? String(preset.split(separator: "@").first ?? "")
        var lines = [
            "Preset: \(name) at \(Int((meta.strength * 100).rounded()))%",
            "Exposure target, \(String(format: "%+.1f", meta.targetEv)) EV",
            "Auto white balance, \(meta.autoWb.rawValue)",
        ]
        if let lut = meta.lut { lines.append("Colour table, \(Int((lut * 100).rounded()))%") }
        return lines.joined(separator: "\n")
    }
}

/// The histogram's own view, so a reply that sets it does not re-run `PanelView`.
struct HistogramBox: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View { HistogramView(histogram: model.histogram, tokens: tokens) }
}

/// Under the histogram: the two clipping switches and the camera settings line (Tauri `Info.tsx`).
struct InfoLines: View {
    @Bindable var model: EditModel
    let tokens: Tokens

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.s) {
                Text("Clipping").fixedSize().accessibilityHidden(true)
                Spacer(minLength: 0)
                Toggle("Highlights", isOn: $model.clipHighlights)
                    .fixedSize()
                    .accessibilityLabel("Highlight clipping")
                    .help("Highlight clipping (J)")
                Toggle("Shadows", isOn: $model.clipShadows)
                    .fixedSize()
                    .accessibilityLabel("Shadow clipping")
                    .help("Shadow clipping (J)")
            }
            .toggleStyle(.switch)
            .controlSize(.mini)
            .disabled(model.current == nil)
            Text(verbatim: Self.exif(model.meta).isEmpty ? " " : Self.exif(model.meta))
                .lineLimit(1).truncationMode(.tail)
                .help(Self.exif(model.meta))
                .accessibilityLabel("Camera settings")
        }
        .font(.scale(.caption))
        .foregroundStyle(tokens(.muted))
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.bottom, Scale.Space.s)
    }

    /// "ILCE-6100 · 35 mm · f/1.8 · 1/250 s · ISO 100": only what the file has (Tauri `exifLine`). Display only.
    static func exif(_ m: Meta?) -> String {
        guard let m else { return "" }
        let shutter = m.shutterS.map { $0 >= 1 ? "\(num($0)) s" : "1/\(Int((1 / $0).rounded())) s" }
        return [
            m.camera ?? m.model, m.lens, m.focalMm.map { "\(num($0)) mm" }, m.aperture.map { "f/\(num($0))" }, shutter,
            m.iso.map { "ISO \($0)" },
        ]
        .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// A number as JavaScript prints it: 35, not 35.0.
    private static func num(_ d: Double) -> String { d == d.rounded() && abs(d) < 1e15 ? String(Int(d)) : "\(d)" }
}

struct HistogramView: View {
    let histogram: Histogram?
    let tokens: Tokens

    var body: some View {
        Canvas { ctx, size in
            guard let h = histogram, let top = h.luma.max(), top > 0 else { return }
            for (bins, token) in [(h.r, Token.danger), (h.g, .success), (h.b, .info), (h.luma, .text)] {
                guard bins.count > 1 else { continue }
                var path = Path()
                path.move(to: CGPoint(x: 0, y: size.height))
                for (i, n) in bins.enumerated() {
                    let x = size.width * Double(i) / Double(bins.count - 1)
                    path.addLine(to: CGPoint(x: x, y: size.height * (1 - min(1, Double(n) / Double(top)))))
                }
                path.addLine(to: CGPoint(x: size.width, y: size.height))
                ctx.fill(path, with: .color(tokens(token).opacity(0.35)))
            }
        }
        .background(tokens(.bg), in: .rect(cornerRadius: Scale.Radius.small))
        .accessibilityLabel("Histogram")
    }
}
