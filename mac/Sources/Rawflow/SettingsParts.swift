// SPDX-License-Identifier: GPL-3.0-or-later
// The pieces of the Settings page: a row, the light on the row a link leads to, a section that opens in place and the two
// pictures of the Import page.
import RawflowKit
import enum RawflowProtocol.ImportPageStyle
import SwiftUI

enum SettingsMetrics {
    static let icon: CGFloat = 20
}

/// Icon, name, one plain line and the control at the right. An error takes the line's place, so nothing jumps.
struct SettingRow<Control: View>: View {
    let icon: String
    let name: String
    let about: String
    var error: String?
    /// "Saved" beside the name; its place is kept while it is not there.
    var saved = false
    let tokens: Tokens
    @ViewBuilder var control: Control
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: Scale.Space.m) {
            Image(systemName: icon).foregroundStyle(tokens(.muted)).frame(width: SettingsMetrics.icon)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: Scale.Space.xs) {
                HStack(spacing: Scale.Space.s) {
                    Text(verbatim: name).fontWeight(.semibold)
                    DoneLabel("Saved", tokens).font(.scale(.caption))
                        .opacity(saved ? 1 : 0).accessibilityHidden(!saved)
                        .motion(saved ? .standard : .exit, value: saved)
                }
                ZStack(alignment: .topLeading) {
                    Text(verbatim: about).font(.scale(.label)).muted(tokens).opacity(error == nil ? 1 : 0)
                        .accessibilityHidden(error != nil)
                        .help(Text(verbatim: about))
                    if let error { NoticeLine(.error, error, tokens).transition(policy.fade) }
                }
                .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: Scale.Space.s)
            control
        }
        .padding(.vertical, Scale.Space.m)
    }
}

/// The line between two rows.
struct SettingsRule: View {
    let tokens: Tokens

    var body: some View { Divider().overlay(Rectangle().fill(tokens(.line))) }
}

/// The row a link leads to is lit for 1.7 s: a tint and an outline.
private struct LitRow: ViewModifier {
    let app: AppModel
    let row: SettingsRow
    let tokens: Tokens

    func body(content: Content) -> some View {
        let lit = app.settingsRow == row
        content
            .padding(.horizontal, Scale.Space.s)
            .background {
                RoundedRectangle(cornerRadius: Scale.Radius.medium).fill(tokens(.accent).opacity(lit ? 0.14 : 0))
                    .strokeBorder(tokens(.accent).opacity(lit ? 1 : 0))
                    .motion(.large, value: lit)
            }
            .padding(.horizontal, -Scale.Space.s)
            // Counted from when the row is there, which for a list still being read is later than the click.
            .task(id: lit) {
                guard lit else { return }
                do { try await Task.sleep(for: .seconds(1.7)) } catch { return }
                app.settingsRow = nil
            }
    }
}

extension View {
    func litRow(_ row: SettingsRow, _ app: AppModel, _ tokens: Tokens) -> some View {
        modifier(LitRow(app: app, row: row, tokens: tokens))
    }
}

/// A section that opens in place.
struct SettingsFold<Content: View>: View {
    let title: String
    @Binding var open: Bool
    let help: String
    let tokens: Tokens
    @ViewBuilder let content: Content
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button {
                policy.easeIfClicked(open ? .exit : .standard) { open.toggle() }
            } label: {
                HStack(spacing: Scale.Space.m) {
                    Image(systemName: "chevron.right").rotationEffect(.degrees(open ? 90 : 0))
                        .frame(width: SettingsMetrics.icon).accessibilityHidden(true)
                    Text(verbatim: title)
                }
            }
            .kitButton(.row(), tokens)
            .padding(.horizontal, -Scale.Space.s)
            .accessibilityValue(open ? "Open" : "Closed")
            .help(Text(verbatim: help))
            if open { content.transition(startedByPointer ? policy.fade : .identity) }
        }
        .padding(.vertical, Scale.Space.s)
    }
}

/// The two ways to draw an import, as small pictures.
struct ImportStylePicker: View {
    let selection: ImportPageStyle
    let tokens: Tokens
    let choose: (ImportPageStyle) -> Void

    var body: some View {
        HStack(spacing: Scale.Space.l) {
            ForEach([ImportPageStyle.cupboard, .lightTable], id: \.self) { style in
                let on = style == selection
                let title = style == .cupboard ? "Drying cupboard" : "Light table"
                Button { choose(style) } label: {
                    VStack(spacing: Scale.Space.s) {
                        picture(style)
                            .frame(width: 208, height: 92)
                            .clipShape(.rect(cornerRadius: Scale.Radius.medium))
                            .picked(on, tokens, grows: startedByPointer)
                        Text(verbatim: title).font(.scale(.label)).fontWeight(on ? .semibold : .regular)
                    }
                }
                .kitButton(.tile, tokens)
                .tileRing(tokens)
                .accessibilityLabel(Text(verbatim: title))
                .accessibilityAddTraits(on ? .isSelected : [])
                .help(style == .cupboard ? "Film hangs in strips while it is copied" : "Strips lie on a lit glass")
            }
        }
    }

    private func picture(_ style: ImportPageStyle) -> some View {
        Canvas { context, size in
            func fill(_ rect: CGRect, _ colour: Color) { context.fill(Path(rect), with: .color(colour)) }
            let frames = [Matter.lamp, .lamp, .milk, .milk, .cord]
            switch style {
            case .cupboard:
                fill(CGRect(origin: .zero, size: size), tokens(Matter.roomMid))
                fill(CGRect(x: 0, y: 11, width: size.width, height: 2), tokens(Matter.cord))
                for i in 0..<5 {
                    let x = 18 + CGFloat(i) * 38
                    let count = i % 2 == 0 ? 5 : 4
                    fill(CGRect(x: x, y: 13, width: 22, height: CGFloat(count) * 14 + 3), tokens(Matter.film))
                    for f in 0..<count {
                        fill(CGRect(x: x + 3, y: 16 + CGFloat(f) * 14, width: 16, height: 11), tokens(frames[(f + i) % 5]))
                    }
                    fill(CGRect(x: x + 8, y: 7, width: 6, height: 12), tokens(Matter.peg))
                }
            case .lightTable:
                fill(CGRect(origin: .zero, size: size), tokens(Matter.lamp))
                for row in 0..<3 {
                    let y = 9 + CGFloat(row) * 27
                    fill(CGRect(x: 12, y: y, width: size.width - 24, height: 21), tokens(Matter.film))
                    for f in 0..<8 {
                        fill(
                            CGRect(x: 15 + CGFloat(f) * 23, y: y + 3, width: 20, height: 15),
                            tokens([Matter.peg, .cord, .milk][(f + row) % 3]))
                    }
                }
                context.stroke(
                    Path(ellipseIn: CGRect(x: 124, y: 22, width: 48, height: 48)), with: .color(tokens(Matter.safelight)),
                    lineWidth: 4)
            }
        }
        .accessibilityHidden(true)
    }
}
