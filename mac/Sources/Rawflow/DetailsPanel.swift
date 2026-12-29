// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit column's Details tab (new, not in Tauri): close-ups of the photo, its description (title, caption, keywords, creator,
// copyright, stars, flag), edited in place, then its file and camera facts as the core lists them (`library_details`):
// "Important" (with the edit's exposure target), what the file does not record, and "All (A–Z)" under a filter field. A click on a fact copies it. Layout
// and input only: the rows, their order, their text and every limit are the core's; the filter only hides rows on screen.
import RawflowKit
import struct RawflowProtocol.Detail2
import struct RawflowProtocol.Details
import enum RawflowProtocol.Flag
import struct RawflowProtocol.PhotoInfo
import SwiftUI

/// The text fields of a photo's description, in the order shown.
enum InfoField: String, CaseIterable {
    case title, caption, keywords, creator, copyright

    var label: String { rawValue.capitalized }

    var placeholder: String {
        switch self {
        case .title: "Add a title"
        case .caption: "Add a caption"
        case .keywords: "Add keywords, with commas"
        case .creator: "Add a creator"
        case .copyright: "Add a copyright"
        }
    }

    func text(_ info: PhotoInfo) -> String {
        switch self {
        case .title: info.title
        case .caption: info.caption
        case .keywords: info.keywords.joined(separator: ", ")
        case .creator: info.creator
        case .copyright: info.copyright
        }
    }

    /// `info` with this field typed as `text`; the core trims it and drops empty and repeated keywords.
    func set(_ text: String, in info: PhotoInfo) -> PhotoInfo {
        PhotoInfo(
            caption: self == .caption ? text : info.caption, copyright: self == .copyright ? text : info.copyright,
            creator: self == .creator ? text : info.creator,
            keywords: self == .keywords ? text.split(separator: ",").map(String.init) : info.keywords,
            title: self == .title ? text : info.title)
    }
}

struct DetailsPanel: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    /// The row (or Copy all) that says "Copied" just now, and how often something was copied.
    @State private var copied: PanelStop?
    @State private var copies = 0
    @Environment(\.uiPolicy) private var policy

    // The groups and the rows that are not facts, as `EditModel.panelStops` names them.
    static let closeups = "details.closeups"
    static let description = "details.description"
    static let important = "details.important"
    static let all = "details.all"
    static let rating = "rating"
    static let flag = "flag"
    static let copyAll = "copy_all"

    /// Width of the label column, the same on every row so the values line up.
    fileprivate static let labelWidth: CGFloat = 110
    private static let exposureHeight: CGFloat = 52

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            facts
            describe
                .padding(.horizontal, PanelView.rowPadding)
                .padding(.vertical, Scale.Space.s)
                .environment(\.panelSection, Self.description)
            CloseUpsFold(model: model, tokens: tokens)
            if let details = model.details { everything(details) }
        }
        .task(id: copies) {
            guard copied != nil, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            policy.withMotion(.exit) { copied = nil }
        }
    }

    // MARK: Description

    private var describe: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            heading("Description")
            // The rows stay in the tree while the next photo's are read, so that a field being typed in can save itself.
            VStack(alignment: .leading, spacing: 0) {
                ForEach(InfoField.allCases, id: \.self) { InfoRow(model: model, field: $0, tokens: tokens) }
            }
            .disabled(model.info == nil)
            .loading(infoLoading, label: "Reading the description…") { skeletonRows(InfoField.allCases.count) }
            .task(id: model.detailsKey) { await model.loadInfo() }
            if model.hash == nil, !model.opening {
                NoticeLine(.info, "You can describe this photo once rawflow has read its file.", tokens)
                    .fixedSize(horizontal: false, vertical: true)
            } else if let error = model.infoError, model.info == nil {
                NoticeLine(.error, error, tokens).fixedSize(horizontal: false, vertical: true)
                Button("Try again") { Task { await model.loadInfo() } }.kitButton(.link, tokens)
            }
            RatingStars(rating: model.currentRating, keys: false, tokens: tokens, rate: rate)
                .panelStop(Self.rating, ring: tokens)
                .onPanelKey { key in
                    switch key {
                    case .step(let by) where abs(by) == 1: rate(min(5, max(0, model.currentRating + Int(by))))
                    case .reset: rate(0)
                    default: return false
                    }
                    return true
                }
            FlagChips(flag: model.currentFlag, tokens: tokens, set: flag)
                .panelStop(Self.flag, ring: tokens)
                .onPanelKey { key in
                    switch key {
                    case .step(let by) where abs(by) == 1:
                        let order: [Flag] = [.pick, .reject, .none]  // as the chips stand
                        let next = (order.firstIndex(of: model.currentFlag) ?? 0) + Int(by)
                        if order.indices.contains(next) { flag(order[next]) }
                    case .reset: flag(.none)
                    default: return false
                    }
                    return true
                }
        }
    }

    private var infoLoading: Bool {
        model.info == nil && model.infoError == nil && (model.hash != nil || model.opening)
    }

    private func rate(_ n: Int) {
        if let open = model.current, n != model.currentRating { model.app.rate(n, targets: [open]) }
    }

    private func flag(_ f: Flag) {
        if let open = model.current { model.app.flag(f, targets: [open]) }
    }

    // MARK: Facts

    private var facts: some View {
        Group {
            if let details = model.details {
                content(details)
            } else if model.current?.path == nil {
                StateCard(
                    tokens: tokens, icon: "externaldrive.badge.xmark", title: "No details",
                    message: "This photo's file is not available. Connect its drive to see them.")
            } else if model.detailsFailed {
                StateCard(
                    tokens: tokens, icon: "exclamationmark.triangle", iconToken: .danger, title: "No details",
                    message: "The details of this photo could not be read.",
                    action: KitAction("Try again") { Task { await model.loadDetails() } })
            } else {
                Color.clear
            }
        }
        .loading(loading, label: "Reading the details…") { skeleton }
        // Each photo opened (and its hash, once known) reads its own rows; the tab is only in the tree while it is open.
        .task(id: model.detailsKey) { await model.loadDetails() }
    }

    private var loading: Bool { model.details == nil && !model.detailsFailed && model.current?.path != nil }

    private var skeleton: some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            Skeleton(tokens: tokens).frame(height: Self.exposureHeight)
            skeletonRows(EditModel.iconFacts.count)
        }
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, Scale.Space.s)
    }

    private func skeletonRows(_ count: Int) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(0..<count, id: \.self) { _ in
                HStack(spacing: Scale.Space.s) {
                    SkeletonText(tokens: tokens).frame(width: Self.labelWidth)
                    SkeletonText(tokens: tokens)
                }
                .frame(minHeight: UIPolicy.minimumTarget)
            }
        }
    }

    private func content(_ details: Details) -> some View {
        VStack(alignment: .leading, spacing: Scale.Space.s) {
            HStack(alignment: .top, spacing: 0) {
                ForEach(EditModel.exposureFacts, id: \.self) { exposure($0) }
            }
            .frame(height: Self.exposureHeight)
            VStack(spacing: 0) { ForEach(model.facts(EditModel.iconFacts), id: \.label) { iconRow($0) } }
            HStack(spacing: Scale.Space.s) {
                Button("Copy all details") { copyAll(details) }
                    .kitButton(.link, tokens)
                    .help("Copy the description and every detail as text")
                    .panelStop(Self.copyAll, ring: tokens)
                    .onPanelKey {
                        if $0 == .enter { copyAll(details) }
                        return $0 == .enter
                    }
                if copied?.control == Self.copyAll { DoneLabel("Copied", tokens) }
            }
        }
        .environment(\.panelSection, Self.important)
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, Scale.Space.s)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// One of the four exposure numbers, large, with its name under it.
    private func exposure(_ name: String) -> some View {
        let fact = model.facts([name]).first
        let stop = PanelStop(section: Self.important, control: name)
        let act = { if let fact { copy(fact.value, saying: name, at: stop) } }
        return Button(action: act) {
            VStack(spacing: Scale.Space.xs / 2) {
                Text(verbatim: fact.map { Self.short($0) } ?? "–")
                    .font(.scale(.heading)).fontWeight(.medium).monospacedDigit()
                    .foregroundStyle(tokens(fact == nil ? .muted : .text))
                    .lineLimit(1).minimumScaleFactor(0.8)
                    .opacity(copied == stop ? 0 : 1)
                    .overlay {
                        if copied == stop { Image(systemName: "checkmark").foregroundStyle(tokens(.success)) }
                    }
                Text(verbatim: name == "Focal length" ? "Focal" : name)
                    .font(.scale(.caption)).foregroundStyle(tokens(.muted)).lineLimit(1)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .padding(.horizontal, -Scale.Space.s)
        }
        .kitButton(.row(), tokens)
        .disabled(fact == nil)
        .help(Text(verbatim: fact.map { "\(name): \($0.value). Click to copy" } ?? "\(name) is not recorded in this file"))
        .accessibilityLabel(Text(verbatim: "\(name), \(fact?.value ?? "not recorded")"))
        .accessibilityHint("Copies the value")
        .panelStop(name, ring: tokens)
        .onPanelKey {
            if $0 == .enter { act() }
            return $0 == .enter
        }
    }

    /// "1/250" is a shutter time without its unit; the name under it says so.
    private static func short(_ fact: Detail2) -> String {
        fact.label == "Shutter" && fact.value.hasPrefix("1/") ? String(fact.value.dropLast(2)) : fact.value
    }

    /// The symbol of a fact that stands with an icon instead of a label.
    private static func symbol(_ label: String) -> String {
        switch label {
        case "Camera": "camera"
        case "Lens": "camera.aperture"
        case "Captured": "calendar"
        case "GPS": "mappin.and.ellipse"
        case "Dimensions": "aspectratio"
        case "File size": "internaldrive"
        default: "doc"
        }
    }

    /// What a photographer calls it, for the tooltip and VoiceOver.
    private static func spoken(_ label: String) -> String {
        switch label {
        case "Captured": "Date taken"
        case "GPS": "Place"
        default: label
        }
    }

    private func iconRow(_ fact: Detail2) -> some View {
        let stop = PanelStop(section: Self.important, control: fact.label)
        let name = Self.spoken(fact.label)
        let act = { copy(fact.value, saying: name, at: stop) }
        return Button(action: act) {
            HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
                Image(systemName: Self.symbol(fact.label)).foregroundStyle(tokens(.muted)).frame(width: 20)
                Text(verbatim: fact.value).fixedSize(horizontal: false, vertical: true)
                    .opacity(copied == stop ? 0 : 1)
                    .overlay(alignment: .topLeading) { if copied == stop { DoneLabel("Copied", tokens).fixedSize() } }
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.vertical, Scale.Space.xs)
        }
        .kitButton(.row(), tokens)
        .help(Text(verbatim: "\(name). Click to copy"))
        .accessibilityLabel(Text(verbatim: "\(name), \(fact.value)"))
        .accessibilityHint("Copies the value")
        .panelStop(fact.label, ring: tokens)
        .onPanelKey {
            if $0 == .enter { act() }
            return $0 == .enter
        }
        .padding(.horizontal, -Scale.Space.s)
    }

    /// Every other fact, with a search. Closed until asked for.
    private func everything(_ details: Details) -> some View {
        let open = Binding(
            get: { model.openSections.contains(Self.all) },
            set: { on in
                policy.easeIfClicked(on ? .standard : .exit) {
                    if on { model.openSections.insert(Self.all) } else { model.openSections.remove(Self.all) }
                }
            })
        return VStack(alignment: .leading, spacing: Scale.Space.xs) {
            Disclosure(title: "All details", open: open, tokens: tokens).panelStop(nil)
            if open.wrappedValue {
                let shown = model.detailsShown
                VStack(alignment: .leading, spacing: Scale.Space.s) {
                    KitField(
                        placeholder: "Search the details", text: $model.detailsFilter, symbol: "magnifyingglass",
                        clear: "Clear the search", tokens: tokens)
                    if shown.isEmpty {
                        HStack {
                            Text(verbatim: "No detail matches “\(model.detailsFilter)”.").foregroundStyle(tokens(.muted))
                            Button("Clear the search") { model.detailsFilter = "" }.kitButton(.link, tokens)
                        }
                    } else {
                        VStack(spacing: 0) { rows(shown, Self.all) }
                    }
                    if model.detailsFilter.isEmpty, !details.missing.isEmpty {
                        Text(verbatim: "Not recorded in this file: \(details.missing.joined(separator: ", "))")
                            .foregroundStyle(tokens(.muted)).fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(.bottom, Scale.Space.s)
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .environment(\.panelSection, Self.all)
    }

    /// A group's heading; ⌥↑ and ⌥↓ stop at it.
    private func heading(_ title: String) -> some View {
        SectionLabel(title, tokens).frame(maxWidth: .infinity, alignment: .leading).panelStop(nil, ring: tokens)
    }

    private func rows(_ rows: [Detail2], _ section: String) -> some View {
        ForEach(rows, id: \.label) { row in
            let stop = PanelStop(section: section, control: row.label)
            let done = copied == stop
            let act = { copy(row.value, saying: row.label, at: stop) }
            Button(action: act) {
                DetailLine(label: row.label, tokens: tokens) {
                    // The tick takes the value's place, so nothing moves.
                    Text(verbatim: row.value).fixedSize(horizontal: false, vertical: true)
                        .opacity(done ? 0 : 1)
                        .overlay(alignment: .topLeading) { if done { DoneLabel("Copied", tokens).fixedSize() } }
                }
                .padding(.vertical, Scale.Space.xs)
            }
            .kitButton(.row(), tokens)
            .help("Click to copy")
            .accessibilityLabel(Text(verbatim: "\(row.label), \(row.value)"))
            .accessibilityHint("Copies the value")
            .panelStop(row.label, ring: tokens)
            .onPanelKey {
                if $0 == .enter { act() }
                return $0 == .enter
            }
            .padding(.horizontal, -Scale.Space.s)  // the button's own inset, so the text lines up with the headings
        }
    }

    // MARK: Copying

    private func copyAll(_ details: Details) {
        let described = model.info.map { info in
            InfoField.allCases.map { Detail2(label: $0.label, value: $0.text(info)) }.filter { !$0.value.isEmpty }
        }
        let lines = ((described ?? []) + model.importantShown + details.all).map { "\($0.label): \($0.value)" }
        copy(
            lines.joined(separator: "\n"), saying: "All details",
            at: PanelStop(section: Self.important, control: Self.copyAll))
    }

    private func copy(_ text: String, saying name: String, at stop: PanelStop) {
        NSPasteboard.general.clearContents()
        guard NSPasteboard.general.setString(text, forType: .string) else {
            model.app.say(.error, "\(name) could not be copied. Try again.")
            return
        }
        copies += 1
        policy.easeIfClicked(.standard) { copied = stop }
        policy.announce("\(name) copied")
    }
}

/// A label in the panel's label column and what stands beside it.
private struct DetailLine<Value: View>: View {
    let label: String
    let tokens: Tokens
    @ViewBuilder let value: Value

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Scale.Space.s) {
            Text(verbatim: label).foregroundStyle(tokens(.muted))
                .frame(width: DetailsPanel.labelWidth, alignment: .leading)
            value.multilineTextAlignment(.leading).frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// One field of the description: a row that turns into a text field on a click or Return. Return saves, and so does
/// leaving the field or the photo; Esc cancels.
private struct InfoRow: View {
    let model: EditModel
    let field: InfoField
    let tokens: Tokens
    /// The text being typed; nil when not editing.
    @State private var draft: String?
    /// What the field held, and the photo it is of, when the typing began: the photo may change before the save.
    @State private var original = ""
    @State private var photo = ""
    @State private var focused = false
    @State private var tries = 0
    @State private var saved = false
    @State private var saves = 0
    @Environment(\.panelFocus) private var focus
    @Environment(\.panelSection) private var section
    @Environment(\.uiPolicy) private var policy

    private var shown: String { model.info.map(field.text) ?? "" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                if draft != nil { editor } else { row }
            }
            .panelStop(field.rawValue, ring: tokens)
            .onPanelKey { key in
                guard key == .enter, draft == nil else { return false }
                begin()
                return true
            }
            .shake(trigger: tries)
            if let refused = model.refusedInfo[field] { ErrorSlot(text: refused.reason, lines: 2, tokens: tokens) }
        }
        .onChange(of: model.hash) {
            commit()
            saved = false
        }
        .onDisappear { commit() }
        .task(id: saves) {
            guard saved, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            policy.withMotion(.exit) { saved = false }
        }
    }

    private var row: some View {
        Button(action: begin) {
            DetailLine(label: field.label, tokens: tokens) {
                Text(verbatim: shown.isEmpty ? field.placeholder : shown)
                    .foregroundStyle(tokens(shown.isEmpty ? .muted : .text))
                    .fixedSize(horizontal: false, vertical: true)
            }
            .overlay(alignment: .topLeading) {
                // At the end of the label's column, so the new value stays in sight.
                if saved {
                    DoneLabel("Saved", tokens).font(.scale(.caption)).fixedSize()
                        .frame(width: DetailsPanel.labelWidth, alignment: .trailing)
                }
            }
            .padding(.vertical, Scale.Space.xs)
        }
        .kitButton(.row(), tokens)
        .help(Text(verbatim: "Click to edit the \(field.rawValue)"))
        .accessibilityLabel(Text(verbatim: "\(field.label), \(shown.isEmpty ? "empty" : shown)"))
        .accessibilityHint("Edits the \(field.rawValue)")
        .padding(.horizontal, -Scale.Space.s)
    }

    private var editor: some View {
        DetailLine(label: field.label, tokens: tokens) {
            KitField(
                placeholder: field.placeholder, text: Binding(get: { draft ?? "" }, set: { if draft != nil { draft = $0 } }),
                focus: $focused, spoken: field.label, tokens: tokens
            )
            .onAppear { focused = true }
            .onChange(of: focused) { _, on in if !on { commit() } }
            .onSubmit {
                commit()
                standOnRow()
            }
            .onExitCommand {
                draft = nil
                model.dropRefused(field)
                standOnRow()
            }
        }
    }

    private func standOnRow() { focus?.wrappedValue = PanelStop(section: section, control: field.rawValue) }

    private func begin() {
        guard let hash = model.hash, model.info != nil else { return }
        (photo, original, saved) = (hash, shown, false)
        draft = model.refusedInfo[field]?.text ?? shown
    }

    /// Closes the field and saves what was typed, for the photo it was typed for. Once per edit: the second call of a
    /// Return that also takes the focus away finds no draft.
    private func commit() {
        guard let text = draft else { return }
        draft = nil
        model.dropRefused(field)
        guard text != original else { return }
        let photo = photo
        Task {
            let reason = await model.saveInfo(field, text, of: photo)
            guard model.hash == photo, model.infoShown else { return }  // else the model has said it
            if let reason {
                tries += 1
                policy.announce(reason)
            } else {
                saves += 1
                policy.withMotion(.standard) { saved = true }
                policy.announce("\(field.label) saved")
            }
        }
    }
}
