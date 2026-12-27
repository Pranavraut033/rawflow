// SPDX-License-Identifier: GPL-3.0-or-later
// The "Close-ups" fold at the top of the Details tab (new, not in Tauri): a 1:1 loupe of the edited photo around the
// pointer, and a small crop of each face the core finds; a click on one zooms the photo to it. The renders, the face
// boxes and the zoom are `EditModel`'s; both rows keep their height, so nothing jumps when an image arrives.
import RawflowKit
import SwiftUI

struct CloseUpsFold: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @Environment(\.displayScale) private var scale
    @Environment(\.uiPolicy) private var policy

    // The stops of its rows (`EditModel.panelStops`).
    static let loupe = "loupe"
    static func face(_ id: Int) -> String { "face.\(id)" }

    /// The faces of a photo that can be looked at have not been answered yet.
    private var looking: Bool {
        !model.facesKnown && !model.facesFailed && (model.opening || model.disabled == nil)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Scale.Space.xs) {
            Disclosure(title: "Close-ups", open: $model.closeupsOpen, tokens: tokens).panelStop(nil)
            if model.closeupsOpen {
                VStack(alignment: .leading, spacing: Scale.Space.s) {
                    Toggle("Loupe", isOn: loupeOn).toggleStyle(.switch).controlSize(.mini)
                        .panelStop(Self.loupe, ring: tokens)
                        .foldKeys(loupeOn)
                    if model.loupeOn { loupe.transition(policy.fade) }
                    faces
                }
                .padding(.bottom, Scale.Space.xs)
                .transition(policy.fade)
            }
        }
        .panelFold(tokens)
        .environment(\.panelSection, DetailsPanel.closeups)
        .onAppear { model.closeupsSoon() }  // a tool that stood in the panel's place has closed
    }

    /// A click on the switch eases the loupe in and out; a key does it at once.
    private var loupeOn: Binding<Bool> {
        Binding(
            get: { model.loupeOn },
            set: { on in policy.easeIfClicked(on ? .standard : .exit) { model.loupeOn = on } })
    }

    /// Follows the pointer, so its picture is never animated.
    private var loupe: some View {
        ZStack {
            Rectangle().fill(tokens(.photoSurround))
            if let image = model.loupe {
                Image(decorative: image, scale: scale).resizable().scaledToFill()
            } else {
                Label("Move over the photo to look closer", systemImage: "plus.magnifyingglass")
                    .foregroundStyle(tokens(.muted))
            }
        }
        .frame(width: EditModel.loupeSize.width, height: EditModel.loupeSize.height)
        .clipShape(.rect(cornerRadius: Scale.Radius.medium))
        .overlay { RoundedRectangle(cornerRadius: Scale.Radius.medium).strokeBorder(tokens(.line)) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "Loupe, the photo at 100 % under the pointer"))
    }

    private var faces: some View {
        HStack(spacing: 0) {
            ForEach(model.faces) { face in
                Button { model.zoomToFace(face.id) } label: { tile(face) }
                    .ringButton(tokens, cornerRadius: Scale.Radius.medium)
                    .panelStop(Self.face(face.id), ring: tokens)
                    .onPanelKey {
                        if $0 == .enter { model.zoomToFace(face.id) }
                        return $0 == .enter
                    }
                    .disabled(!model.canZoom)
                    .help("Zoom to this face")
                    .accessibilityLabel(Text(verbatim: "Face \(face.id + 1), zoom to it"))
            }
            if model.faces.isEmpty {
                Text(verbatim: model.facesFailed ? "The faces could not be read." : "No faces found")
                    .foregroundStyle(tokens(.muted))
            }
        }
        .frame(maxWidth: .infinity, minHeight: Self.rowHeight, maxHeight: Self.rowHeight, alignment: .leading)
        .loading(looking, label: "Looking for faces…") {
            HStack(spacing: Self.rim * 2) {
                ForEach(0..<EditModel.mostFaces, id: \.self) { _ in
                    Skeleton(tokens: tokens, cornerRadius: Scale.Radius.medium)
                        .frame(width: EditModel.faceSide, height: EditModel.faceSide)
                }
            }
            .padding(Self.rim)
        }
    }

    /// The button's hover fill shows as a rim round the picture.
    private static let rim: CGFloat = 2
    private static let rowHeight = EditModel.faceSide + rim * 2

    private func tile(_ face: EditModel.CloseFace) -> some View {
        ZStack {
            Skeleton(tokens: tokens).opacity(face.image == nil ? 1 : 0)
            if let image = face.image {
                Image(decorative: image, scale: scale).resizable().scaledToFill().transition(policy.fade)
            }
        }
        .frame(width: EditModel.faceSide, height: EditModel.faceSide)
        .clipShape(.rect(cornerRadius: Scale.Radius.medium))
        .motion(.exit, value: face.image != nil)
        .padding(Self.rim)
        .contentShape(.rect)
    }
}
