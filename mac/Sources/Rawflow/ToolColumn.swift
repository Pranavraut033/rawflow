// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view's tools, with their names, on the right edge (S15 §3.1). What each opens stands beside the column.
import RawflowKit
import SwiftUI

struct ToolColumn: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    let focus: FocusState<FocusStop?>.Binding
    let tab: (KeyPress, FocusStop) -> KeyPress.Result
    /// Where the keyboard stands: ↑ and ↓ only move it, Return opens. Nil is Auto, above the tools.
    @State private var at: EditTool? = .fineTune
    @State private var byPointer = false
    /// The ring is for the keyboard; a click leaves none.
    @State private var ring = false
    /// Counts clicks on a tool, for its icon's bounce.
    @State private var clicks: [EditTool: Int] = [:]
    @Namespace private var space
    @Environment(\.uiPolicy) private var policy

    static let width: CGFloat = 72

    private func off(_ tool: EditTool) -> Bool { tool.panel == nil && model.controlsOff }

    var body: some View {
        VStack(spacing: Scale.Space.xs / 2) {
            auto
            Rectangle().fill(tokens(.line)).frame(height: 1).padding(Scale.Space.s).accessibilityHidden(true)
            ForEach(EditTool.allCases, id: \.self) { button($0) }
            Spacer(minLength: 0)
        }
        .padding(.vertical, Scale.Space.s)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .slides(byPointer, value: model.tool)
        .focusable()
        .focused(focus, equals: .toolStrip)
        .focusEffectDisabled()
        .onChange(of: model.tool, initial: true) { _, now in (at, byPointer) = (now, false) }
        .onChange(of: focus.wrappedValue == .toolStrip) { _, here in if here { ring = !startedByPointer } }
        .onKeyPress(keys: [.tab, EditView.backTab]) { tab($0, .toolStrip) }
        .onPanelKey { key in
            ring = true
            switch key {
            case .control(let by):
                let free: [EditTool?] = (model.controlsOff ? [] : [nil]) + EditTool.allCases.filter { !off($0) }
                if let i = free.firstIndex(of: at), free.indices.contains(i + by) { at = free[i + by] }
            case .enter: if let at { model.openTool(at) } else { model.autoFix(.all) }
            case .tab(let i): model.openTool(EditTool.allCases[i])
            case .leave where !model.cropping && !model.toolOpen: focus.wrappedValue = .photo
            default: return false
            }
            return true
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Edit tools")
    }

    private var auto: some View {
        AutoMaster(model: model, tokens: tokens) { if startedByPointer { ring = false } }
            .overlay {
                FocusRingShape(on: ring && focus.wrappedValue == .toolStrip && at == nil, tokens: tokens, cornerRadius: Scale.Radius.medium)
            }
    }

    private func button(_ tool: EditTool) -> some View {
        let on = tool == model.tool
        return Button {
            byPointer = startedByPointer && !on
            if startedByPointer { ring = false }
            if startedByPointer, !policy.settings.reduceMotion { clicks[tool, default: 0] += 1 }
            model.openTool(tool)
        } label: {
            VStack(spacing: Scale.Space.xs) {
                Image(systemName: tool.symbol).font(.title3).foregroundStyle(tokens(on ? .accent : .muted))
                    .symbolEffect(.bounce, value: clicks[tool, default: 0])
                    .frame(height: 20)
                Text(verbatim: tool.title).font(.scale(.caption)).fontWeight(on ? .semibold : .regular)
                    .foregroundStyle(tokens(on ? .text : .muted)).lineLimit(1)
            }
            .frame(width: Self.width - Scale.Space.s, height: 52)
            .background {
                if on {
                    RoundedRectangle(cornerRadius: Scale.Radius.medium).fill(tokens(.text).opacity(0.08))
                        .matchedGeometryEffect(id: "open", in: space)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(ToolButtonStyle(tokens: tokens))
        .overlay {
            FocusRingShape(on: ring && focus.wrappedValue == .toolStrip && at == tool, tokens: tokens, cornerRadius: Scale.Radius.medium)
        }
        .disabled(off(tool))
        .help(Text(verbatim: EditView.tip(tool.title, Self.key(tool), model.app.router) + ": " + tool.help))
        .accessibilityLabel(Text(verbatim: tool.title))
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private static func key(_ tool: EditTool) -> String? {
        switch tool {
        case .crop: "tool.crop"
        case .masks: "tool.masks"
        case .retouch: "tool.retouch"
        default: nil
        }
    }
}
