// SPDX-License-Identifier: GPL-3.0-or-later
// One section of the Fine-tune panel, and the fold heading.
import RawflowKit
// Named one by one: the generated `View` (`preview::View`) would hide SwiftUI's.
import enum RawflowProtocol.AutoWb
import struct RawflowProtocol.PanelControl
import struct RawflowProtocol.PanelSection
import SwiftUI

/// A fold's heading, with the keys of one. A click eases the change, a key makes it at once.
struct Disclosure: View {
    let title: String
    @Binding var open: Bool
    let tokens: Tokens

    var body: some View { PanelSectionHeader(title: title, open: $open, tokens: tokens).foldKeys($open) }
}

/// One panel section: a header that opens and closes it, its front controls, then "More" in place (S10 §2.2).
/// Rows keep the section's own inset, so "More" rows line up with the front rows and get the same slider width.
struct SectionView: View {
    @Bindable var model: EditModel
    let section: PanelSection
    let tokens: Tokens
    @Environment(\.uiPolicy) private var policy

    /// The stop of a section's "More".
    static let more = "more"

    private var expanded: Bool { model.openSections.contains(section.id) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PanelSectionHeader(title: section.label, symbol: Self.symbol(section.id), open: model.open(section.id), tokens: tokens) {
                if expanded {
                    buttons.transition(policy.fade)
                } else if model.isEdited(section.id) {
                    Text("Edited").font(.scale(.caption)).foregroundStyle(tokens(.muted)).transition(policy.fade)
                }
            }
            .foldKeys(model.open(section.id))
            .panelStop(nil)
            if expanded {
                VStack(alignment: .leading, spacing: 0) {
                    if section.id == "wb" { AutoWbCaption(model: model, tokens: tokens) }
                    rows(model.controls(section, \.front))
                    // The core leaves "More" empty unless it hides two or more controls behind a front one (S10-A20).
                    let more = model.controls(section, \.more)
                    if !more.isEmpty {
                        moreButton
                        if model.moreOpen.contains(section.id) {
                            VStack(alignment: .leading, spacing: 0) { rows(more) }.transition(policy.fade)
                        }
                    }
                }
                .padding(.bottom, Scale.Space.s)
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .environment(\.panelSection, section.id)
        .task(id: model.reveal) {  // "Go to" a control of this section: open it and its "More"
            guard let id = model.reveal, section.controls.contains(where: { $0.id == id }) else { return }
            model.openSections.insert(section.id)
            if model.controls(section, \.more).contains(where: { $0.id == id }) { model.moreOpen.insert(section.id) }
        }
    }

    /// The header's small buttons: Auto where the section has one, then Reset.
    @ViewBuilder private var buttons: some View {
        if let auto = section.controls.first(where: { $0.kind == .auto }) {
            Button { model.autoLight() } label: { Text(verbatim: auto.label) }
                .kitButton(.chip(on: false), tokens, busy: model.autoEditing == .light)
                .help("Auto light adjustments")
        }
        if section.id == "detail" {
            Button("Auto") { model.autoNoise() }
                .kitButton(.chip(on: false), tokens, busy: model.autoEditing == .noise)
                .help("Auto noise reduction")
                .accessibilityLabel("Auto noise reduction")
        }
        Button("Reset") { model.resetSection(section.id) }
            .kitButton(.chip(on: false), tokens)
            .disabled(!model.canReset(section: section.id))
            .help(Text(verbatim: "Reset \(section.label)"))
            .accessibilityLabel(Text(verbatim: "Reset \(section.label)"))
    }

    private var moreButton: some View {
        let open = Binding(
            get: { model.moreOpen.contains(section.id) },
            set: { if $0 { model.moreOpen.insert(section.id) } else { model.moreOpen.remove(section.id) } })
        return Button {
            policy.easeIfClicked(open.wrappedValue ? .exit : .standard) { open.wrappedValue.toggle() }
        } label: {
            HStack(spacing: Scale.Space.xs) {
                Text("More")
                Image(systemName: "chevron.right").font(.scale(.caption)).fontWeight(.semibold)
                    .rotationEffect(.degrees(open.wrappedValue ? 90 : 0))
                Spacer()
            }
            .foregroundStyle(tokens(.muted))
            .frame(height: PanelGrid.rowHeight)
            .contentShape(.rect)
        }
        .ringButton(tokens)
        .accessibilityValue(open.wrappedValue ? "expanded" : "collapsed")
        .panelStop(Self.more, ring: tokens)
        .foldKeys(open)
    }

    static func symbol(_ section: String) -> String? {
        switch section {
        case "light": "sun.max"
        case "wb": "thermometer.medium"
        case "colour": "drop"
        case "detail": "triangle"
        case "effects": "sparkles"
        case "optics": "camera.aperture"
        default: nil
        }
    }

    /// Every geometry control lives in the Crop & rotate tool and the spots in Retouch, not in the Fine-tune panel; Auto is
    /// a button in its section's header.
    static func isHiddenInPanel(_ control: PanelControl) -> Bool {
        switch control.kind {
        case .auto, .retouch: true
        default: DocPath.isGeometry(control.id)
        }
    }

    static func hasVisibleControls(_ section: PanelSection) -> Bool {
        section.controls.contains { !isHiddenInPanel($0) }
    }

    /// Whether its layout can change: a section without default front controls, or with nothing but them, always shows
    /// everything, so its controls are not pinned (S10 §2.4).
    static func adapts(_ section: PanelSection) -> Bool {
        let shown = section.controls.filter { !isHiddenInPanel($0) }
        return shown.contains(where: \.front) && !shown.allSatisfy(\.front)
    }

    /// The rows, with a control's `group` heading ("Sharpening") above the first of a run that shares it.
    @ViewBuilder private func rows(_ list: [PanelControl]) -> some View {
        ForEach(Array(list.enumerated()), id: \.element.id) { i, control in
            if let group = control.group, i == 0 || list[i - 1].group != group {
                PanelSubheader(title: group, tokens: tokens)
            }
            PanelControlRow(model: model, control: control, tokens: tokens)
        }
    }
}

/// How far the photo's colour cast is corrected by itself (`FineTune.autoWb`); the section's own values come on top.
private struct AutoWbCaption: View {
    let model: EditModel
    let tokens: Tokens

    var body: some View {
        // Its line is kept while the answer is on its way.
        Text(verbatim: model.fineMeta.map { "Auto white balance: \(Self.word($0.autoWb))" } ?? " ")
            .font(.scale(.caption))
            .foregroundStyle(tokens(.muted))
    }

    private static func word(_ auto: AutoWb) -> String {
        switch auto {
        case .off: "off"
        case .assist: "gentle"
        case .full: "full"
        }
    }
}
