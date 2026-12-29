// SPDX-License-Identifier: GPL-3.0-or-later
// Every photo of a trip and its copy as two frames of film (S15 §5.2): a checked copy lies flat, one that failed, is missing or
// was changed curls up at a corner and is named, and holding it copies it again. Resting on a pair shows its photo large.
import AppKit
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import struct RawflowProtocol.Item
import enum RawflowProtocol.ItemKey
import SwiftUI

/// The pair whose photo is shown large, and where it is on the page. Only that pair says so.
struct SeenPhoto: PreferenceKey {
    struct Seen {
        let item: Item
        let pair: Anchor<CGRect>
        /// The pointer led here: the picture glides. For a key it jumps.
        let glides: Bool
    }

    static var defaultValue: Seen? { nil }
    static func reduce(value: inout Seen?, nextValue: () -> Seen?) { value = value ?? nextValue() }
}

/// The large photo, floating over the page. The pointer goes through it to the pairs.
struct LargePhoto: View {
    let app: AppModel
    let seen: SeenPhoto.Seen?
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    var body: some View {
        GeometryReader { geo in
            let window = CGRect(origin: .zero, size: geo.size)
            ZStack(alignment: .topLeading) {
                // A pair that was scrolled out of the page takes its picture along.
                if let seen, window.intersects(geo[seen.pair]) {
                    let image = app.thumbs[seen.item.key] ?? app.lastThumbs[seen.item.key]
                    let aspect = image.map { $0.size.width / max(1, $0.size.height) } ?? 3 / 2
                    let place = PhotoCopies.picture(aspect: aspect, by: geo[seen.pair], in: window)
                    FadeImage(
                        image: image, failed: app.failedThumbs.contains(seen.item.key), aspect: aspect, tokens: tokens
                    )
                    .overlay { RoundedRectangle(cornerRadius: Scale.Radius.small).strokeBorder(tokens(.line)) }
                    .shadow(color: .black.opacity(0.45), radius: Scale.Space.l, y: Scale.Space.s)
                    .frame(width: place.width, height: place.height)
                    .offset(x: place.minX, y: place.minY)
                    .slides(seen.glides, value: seen.item.key)
                    .transition(seen.glides ? policy.fade : .identity)
                }
            }
            .motion(.exit, value: seen == nil)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

struct CopyPairs: View {
    let app: AppModel
    let m: BackUpModel
    let inLibrary: Bool
    let tokens: Tokens
    let copyAgain: () -> Void
    /// Scrolls the page to a photo.
    let reveal: (ItemKey) -> Void

    /// How long a curled pair is held until it is copied again.
    fileprivate static let hold = Motion(seconds: 0.7, curve: .easeInOut)
    private static let gap = Scale.Space.m

    @State private var width: CGFloat = 0
    /// The pair the keyboard is on.
    @State private var cursor = 0
    /// The pair under the pointer, and the one whose photo is shown large.
    @State private var over: Int?
    /// Where the pointer was at the last arrow key: pairs that scroll by under a still pointer were not pointed at.
    @State private var still: CGPoint?
    @State private var seen: Int?
    @State private var glides = false
    @State private var resting: Task<Void, Never>?
    /// The pair pressed now, by the pointer or by Return.
    @State private var pressed: Int?
    @State private var holding: Task<Void, Never>?
    /// The press ended in a copy, so letting go is not also a click.
    @State private var copied = false
    @FocusState private var focused: Bool

    var body: some View {
        let states = m.copies
        VStack(alignment: .leading, spacing: Scale.Space.m) {
            SectionLabel("Photos and their copies", tokens)
            if !inLibrary {
                NoticeLine(.info, "This trip is not in the library, so its photos cannot be shown here.", tokens)
            } else {
                if let error = m.photosError {
                    AlertLine(tokens: tokens, text: error, action: KitAction("Try again") { Task { await m.readPhotos() } })
                }
                if m.photos != nil || m.photosError == nil {
                    summary(states)
                    grid(states).loading(m.photos == nil, label: "Reading the photos…") { skeleton }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .contentShape(.rect)
        .onHover { if !$0 { close() } }
        // Esc closes the large photo wherever the keyboard is; otherwise it is the window's Back.
        .background {
            if seen != nil {
                Button("Close the large photo", action: close).keyboardShortcut(.cancelAction).focusable(false).opacity(0)
                    .accessibilityHidden(true)
            }
        }
        .onChange(of: seen != nil) { m.showsPhoto = seen != nil }
        .onDisappear {
            m.showsPhoto = false
            resting?.cancel()
            holding?.cancel()
        }
    }

    // MARK: The words over the pairs

    private func summary(_ states: [PairState]) -> some View {
        let count = { (state: PairState) in states.filter { $0 == state }.count }
        let (checked, left) = (count(.checked), count(.leftOut))
        let kinds = [(count(.missing), "missing"), (count(.changed), "changed"), (count(.failed), "failed")].filter { $0.0 > 0 }
        let bad = kinds.reduce(0) { $0 + $1.0 }
        let all = states.count - left
        var words: String
        if m.run.running {
            words = "Each pair shows how its copy went once the backup has ended."
        } else if m.placePlan == nil, m.lastRun == nil {
            words =
                m.checking || !m.destsLoaded ? "Looking up which copies are checked…"
                : m.dest(.raws) == nil ? "Choose where the copies go to see which are checked."
                : "Which copies are checked could not be read."
        } else if all == 0 {
            words = "No photo here is part of this backup."
        } else if checked == all {
            words = all == 1 ? "The copy matches its photo." : "All \(all) copies match their photos."
        } else if bad > 0 {
            words =
                "\(AppModel.photos(bad)) \(bad == 1 ? "has" : "have") no good copy: "
                + kinds.map { "\($0.0) \($0.1)" }.joined(separator: ", ") + ". Press and hold a curled pair to copy again."
        } else if count(.damaged) > 0 {
            words = "Some copies are damaged, and the last check did not say which. Check this backup again under Backups."
        } else if checked > 0 {
            words = "\(checked) of \(all) copies match their photos."
        } else if count(.unknown) > 0, let plan = m.placePlan {
            words = "\(plan.alreadyVerified) of \(plan.selected) files here were checked before. Which ones shows after the next backup."
        } else {
            words = "No copy is checked yet. Back up and check, and each photo lies beside its copy."
        }
        if left > 0, all > 0 { words += " \(AppModel.photos(left)) \(left == 1 ? "is" : "are") left out." }
        // The day belongs to what that backup says, so not to a wait or to photos it has no word on.
        if !m.run.running, checked + bad + count(.damaged) > 0, let day = m.lastRun?.run.verifiedAt {
            words += " Last checked \(BackupWords.day(day))."
        }
        return NoticeLine(
            m.run.running ? .info : bad + count(.damaged) > 0 ? .warning : all > 0 && checked == all ? .success : .info, words, tokens
        )
            .opacity(states.isEmpty ? 0 : 1)
            .accessibilityHidden(states.isEmpty)
    }

    // MARK: The pairs

    private var columns: Int { max(1, Int((width + Self.gap) / (184 + Self.gap))) }

    private func rows(@ViewBuilder _ content: () -> some View) -> some View {
        LazyVGrid(
            columns: Array(repeating: GridItem(.flexible(), spacing: Self.gap), count: columns), spacing: Self.gap,
            content: content)
    }

    private var skeleton: some View {
        rows {
            ForEach(0..<columns * 2, id: \.self) { _ in
                Skeleton(tokens: tokens).aspectRatio(2, contentMode: .fit)
            }
        }
    }

    private func grid(_ states: [PairState]) -> some View {
        let photos = m.photos ?? []
        return rows {
            ForEach(Array(zip(photos, states).enumerated()), id: \.element.0.id) { i, pair in
                CopyPair(
                    app: app, item: pair.0, number: i + 1, state: pair.1, bad: PhotoCopies.bad(m.lastRun?[pair.0]), seen: seen == i, pressed: pressed == i,
                    ring: focused && cursor == i, tokens: tokens,
                    hover: { hover(i, $0) }, press: { press(i) }, release: { release(i, inside: $0) },
                    show: { seen == i ? close() : show(i, glides: false) }, copyAgain: again
                )
                .anchorPreference(key: SeenPhoto.self, value: .bounds) {
                    seen == i ? SeenPhoto.Seen(item: pair.0, pair: $0, glides: glides) : nil
                }
            }
        }
        .focusable()
        .focused($focused)
        .focusEffectDisabled()  // the pair the keyboard is on has the ring
        .onKeyPress(phases: .all, action: key)
        .onChange(of: focused) {
            guard !focused else { return }
            cancelPress()
            if over == nil { close() }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Photos and their copies")
    }

    // MARK: The large photo

    private func show(_ i: Int, glides byPointer: Bool) {
        resting?.cancel()
        glides = byPointer
        seen = i
    }

    private func close() {
        resting?.cancel()
        over = nil
        seen = nil
    }

    /// Half a second on a pair opens its photo; once open it follows the pointer from pair to pair.
    private func hover(_ i: Int, _ inside: Bool) {
        guard inside else {
            // The next pair may have reported the pointer already.
            if over == i {
                over = nil
                resting?.cancel()
            }
            return
        }
        over = i
        guard NSEvent.mouseLocation != still else { return }
        resting?.cancel()
        if seen != nil {
            if seen != i { show(i, glides: true) }
        } else {
            resting = Task {
                try? await Task.sleep(for: .milliseconds(500))
                if !Task.isCancelled { show(i, glides: true) }
            }
        }
    }

    // MARK: Press, hold and keys

    private func again() {
        guard !m.run.running else { return }
        copyAgain()
    }

    private func press(_ i: Int) {
        guard pressed == nil else { return }
        resting?.cancel()
        copied = false
        (pressed, cursor) = (i, i)
        guard m.copies.indices.contains(i), m.copies[i].bad, !m.run.running else { return }
        holding = Task {
            try? await Task.sleep(for: .seconds(Self.hold.seconds))
            guard !Task.isCancelled else { return }
            copied = true
            pressed = nil
            again()
        }
    }

    private func cancelPress() {
        holding?.cancel()
        pressed = nil
    }

    private func release(_ i: Int, inside: Bool) {
        cancelPress()
        focused = true
        if inside, !copied { show(i, glides: true) }
    }

    private func key(_ press: KeyPress) -> KeyPress.Result {
        let last = (m.photos?.count ?? 0) - 1
        guard last >= 0 else { return .ignored }
        let up = press.phase == .up
        switch press.key {
        case .return, .space:
            if press.phase == .down {
                self.press(min(cursor, last))
            } else if up {
                let click = pressed != nil && !copied
                cancelPress()
                if click { seen == cursor ? close() : show(min(cursor, last), glides: false) }
            }
        case .leftArrow, .rightArrow, .upArrow, .downArrow:
            if up { return .handled }
            let step = [.leftArrow: -1, .rightArrow: 1, .upArrow: -columns, .downArrow: columns][press.key] ?? 0
            guard (0...last).contains(cursor + step), let photos = m.photos else { return .handled }
            cancelPress()
            still = NSEvent.mouseLocation
            cursor += step
            if seen != nil { show(cursor, glides: false) }
            reveal(photos[cursor].id)
        default: return .ignored
        }
        return .handled
    }
}

/// A photo and its copy. The copy lies flat once checked, is milky while nothing is known of it, and curls up when it failed.
private struct CopyPair: View {
    let app: AppModel
    let item: Item
    let number: Int
    let state: PairState
    /// Names the copies that are missing or changed.
    let bad: String?
    let seen: Bool
    let pressed: Bool
    let ring: Bool
    let tokens: Tokens
    let hover: (Bool) -> Void
    let press: () -> Void
    /// Let go, and whether still on the pair.
    let release: (Bool) -> Void
    let show: () -> Void
    let copyAgain: () -> Void
    @State private var hovered = false
    @State private var size = CGSize.zero
    @GestureState private var down = false

    private var held: Bool { pressed && state.bad }

    var body: some View {
        let failed = app.failedThumbs.contains(item.key)
        VStack(spacing: Scale.Space.xs) {
            HStack(spacing: Scale.Space.xs) {
                FilmFrame(
                    number: "\(number)  \((item.name as NSString).deletingPathExtension)", chosen: seen, tokens: tokens
                ) { photo(failed) }
                FilmFrame(number: "\(number)", tokens: tokens) {
                    photo(failed)
                        .opacity(state == .leftOut ? 0 : 1)
                        .overlay {
                            if state != .checked, state != .leftOut { Rectangle().fill(tokens(Matter.milk).opacity(0.7)) }
                        }
                }
                .modifier(Curl(amount: state.bad && !held ? 1 : 0, tokens: tokens))
                .motion(held ? CopyPairs.hold : .fast, value: held)
            }
            // Fills while the pair is held; its place is always there.
            Capsule().fill(tokens(.accent)).frame(height: 3)
                .scaleEffect(x: held ? 1 : 0, anchor: .leading)
                .motion(held ? CopyPairs.hold : .fast, value: held)
            HStack(spacing: Scale.Space.xs) {
                Image(systemName: words.symbol)
                Text(verbatim: held ? "Keep holding…" : words.text)
            }
            .font(.scale(.caption)).fontWeight(state.bad ? .semibold : .regular).lineLimit(1)
            .foregroundStyle(tokens(state.bad || state == .damaged ? .warning : .muted))
        }
        .padding(Scale.Space.xs)
        .feedbackFill(
            tokens(.text).opacity(pressed ? 0.14 : hovered ? 0.08 : 0), cornerRadius: Scale.Radius.medium, hovered: hovered,
            pressed: pressed)
        .overlay { FocusRingShape(on: ring, tokens: tokens, cornerRadius: Scale.Radius.medium) }
        .contentShape(.rect)
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
        .hovering($hovered)
        .onChange(of: hovered) { hover(hovered) }
        .gesture(
            DragGesture(minimumDistance: 0)
                .updating($down) { drag, down, _ in down = CGRect(origin: .zero, size: size).contains(drag.location) }
                .onEnded { release(CGRect(origin: .zero, size: size).contains($0.location)) }
        )
        // Also when the pointer slides off the pair, or the system takes the gesture away.
        .onChange(of: down) { if down { press() } else if pressed { release(false) } }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "Photo \(number), \(item.name), \(words.text)"))
        .accessibilityHint(Text(verbatim: state.bad ? bad ?? "" : ""))
        .help(Text(verbatim: state.bad ? bad ?? "" : ""))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { show() }
        .accessibilityActions { if state.bad { Button("Copy again", action: copyAgain) } }
        // Asks again when the key changes (the photo was read) or an edit dropped the image.
        .task(id: app.thumbs[item.key] == nil && !failed ? item.key : nil) { await app.thumbnail(item) }
    }

    private func photo(_ failed: Bool) -> some View {
        FadeImage(
            image: app.thumbs[item.key] ?? app.lastThumbs[item.key], failed: failed, cornerRadius: .zero, tokens: tokens)
    }

    private var words: (symbol: String, text: String) {
        switch state {
        case .checked: ("checkmark.circle", "Copy matches")
        case .unchecked: ("clock", "Not checked yet")
        case .unknown: ("questionmark.circle", "Not known yet")
        case .copying: ("arrow.triangle.2.circlepath", "Copying again…")
        case .leftOut: ("minus.circle", "Left out")
        case .failed: (NoticeKind.warning.symbol, "No good copy")
        case .missing: (NoticeKind.warning.symbol, "Copy missing")
        case .changed: (NoticeKind.warning.symbol, "Copy changed")
        case .damaged: ("questionmark.circle", "Check it again")
        }
    }
}

/// A frame of film that comes loose at its upper right corner: the corner folds over and shows the back of the film.
private struct Curl: ViewModifier, Animatable {
    /// 0 lies flat, 1 is curled.
    var amount: CGFloat
    let tokens: Tokens

    nonisolated var animatableData: CGFloat {
        get { amount }
        set { amount = newValue }
    }

    func body(content: Content) -> some View {
        let fold = 32 * amount
        content
            .clipShape(Loose(fold: fold))
            .overlay(alignment: .topTrailing) {
                Flap()
                    .fill(
                        LinearGradient(
                            colors: [tokens(Matter.filmNumber), tokens(Matter.film)], startPoint: .bottomLeading,
                            endPoint: .topTrailing)
                    )
                    .frame(width: fold, height: fold)
                    .shadow(color: .black.opacity(0.5 * amount), radius: 3, x: -2, y: 3)
            }
            .rotationEffect(.degrees(-2.5 * amount), anchor: .bottomLeading)
    }

    /// The frame without its corner.
    private struct Loose: Shape {
        let fold: CGFloat

        func path(in rect: CGRect) -> Path {
            Path {
                $0.move(to: rect.origin)
                $0.addLine(to: CGPoint(x: rect.maxX - fold, y: rect.minY))
                $0.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + fold))
                $0.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY))
                $0.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
            }
        }
    }

    /// The corner folded over, bent a little, as film does.
    private struct Flap: Shape {
        func path(in rect: CGRect) -> Path {
            let tip = CGPoint(x: rect.minX + rect.width * 0.1, y: rect.maxY - rect.height * 0.1)
            return Path {
                $0.move(to: rect.origin)
                $0.addQuadCurve(to: tip, control: CGPoint(x: rect.minX - rect.width * 0.06, y: rect.midY))
                $0.addQuadCurve(
                    to: CGPoint(x: rect.maxX, y: rect.maxY), control: CGPoint(x: rect.midX, y: rect.maxY + rect.height * 0.06))
            }
        }
    }
}
