// SPDX-License-Identifier: GPL-3.0-or-later
// The filmstrip under the canvas, and its tiles.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Item
import SwiftUI

struct FilmstripView: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        HStack(spacing: 0) {
            // Beside the photos, not among them, so no tile moves.
            if let error = model.itemsError {
                HStack(spacing: Scale.Space.s) {
                    NoticeLine(.error, error, tokens).lineLimit(3)
                    Button("Try again") { Task { await model.app.loadItems() } }.kitButton(.secondary, tokens)
                }
                .padding(.horizontal, Scale.Space.m)
                .frame(maxWidth: model.items.isEmpty ? .infinity : 360)
            }
            ScrollViewReader { scroller in
                ScrollView(.horizontal) {
                    LazyHStack(spacing: Scale.Space.xs) {
                        ForEach(model.items) { item in
                            FilmTile(model: model, item: item, tokens: tokens) { pick(item) }
                        }
                    }
                    .padding(.horizontal, Scale.Space.s)
                    .padding(.vertical, Scale.Space.s)
                }
                // The open photo stays in sight, at once: the arrow keys change it.
                .onChange(of: model.current?.id, initial: true) { _, id in if let id { scroller.scrollTo(id) } }
            }
        }
        .focusable()
        .focused(focus, equals: .filmstrip)
        .focusEffectDisabled() // ponytail: no region ring until the accessibility pass
        .onKeyPress(keys: [.tab, EditView.backTab]) { tab($0, .filmstrip) }
        .onKeyPress { model.app.key($0, focus: .filmstrip) }
    }

    /// Click opens the photo alone, ⌘-click adds or drops one (not the open photo), ⇧-click selects the range from the
    /// anchor (Tauri `Edit.tsx` `pick`). The selection is Library's.
    private func pick(_ item: Item) {
        let app = model.app
        let mods = NSEvent.modifierFlags
        // ⌘ and ⇧ leave the focus on the open photo, so leaving Edit and coming back keeps it open.
        if let open = model.current, mods.contains(.command) || mods.contains(.shift) {
            if app.selection.cursor != open.itemId { app.selection.focus(open.itemId) }
            policy.easeIfClicked(.standard) {
                if mods.contains(.command) {
                    if item.key != open.key { app.selection.toggle(item.itemId, in: app.items) }
                } else {
                    app.selection.selectRange(to: item.itemId, in: app.items)
                }
            }
        } else {
            model.pick(item)
        }
    }
}

/// One photo of the filmstrip. No focus ring: the strip takes the focus as a whole (arrow keys move the photo), and the
/// current photo's stroke shows where you are.
private struct FilmTile: View {
    let model: EditModel
    let item: Item
    let tokens: Tokens
    let pick: () -> Void

    var body: some View {
        let app = model.app
        let image = app.thumbs[item.key]
        let failed = app.failedThumbs.contains(item.key)
        let current = model.current?.key == item.key
        let selected = app.selection.contains(item.key)
        let versions = VersionTabs.badge(item.versions)
        Button(action: pick) {
            FadeImage(
                image: image ?? app.lastThumbs[item.key], failed: failed,
                contentMode: .fill, cornerRadius: Scale.Radius.medium, tokens: tokens
            )
            .frame(width: 96, height: 64)
            .overlay(alignment: .topTrailing) {
                if selected && !current {
                    Image(systemName: "checkmark.circle.fill").font(.scale(.body))
                        .foregroundStyle(tokens(.onAccent), tokens(.accent)).padding(Scale.Space.xs)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if item.offline {
                    HintChip("Offline", symbol: "externaldrive.badge.xmark", tokens).padding(Scale.Space.xs / 2)
                }
            }
            .overlay(alignment: .bottomLeading) {
                if let versions {
                    HintChip("\(versions)", symbol: "square.on.square", tokens).padding(Scale.Space.xs / 2)
                }
            }
            .overlay {
                if current || selected {
                    RoundedRectangle(cornerRadius: Scale.Radius.medium)
                        .strokeBorder(tokens(.info), lineWidth: current ? 2 : 1)
                }
            }
        }
        .kitButton(.tile, tokens)
        .help(Text(verbatim: item.name))
        .accessibilityLabel(Text(verbatim: item.name + (versions.map { ", \($0) versions" } ?? "") + (item.offline ? ", offline" : "")))
        .accessibilityAddTraits(selected ? .isSelected : [])
        // Asks again when the key changes (the photo was read), an edit dropped the image, or a failure was cleared.
        .task(id: image == nil && !failed ? item.key : nil) { await app.thumbnail(item) }
    }
}
