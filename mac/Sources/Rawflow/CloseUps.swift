// SPDX-License-Identifier: GPL-3.0-or-later
// The "Close-ups" fold at the top of the Edit column (new, not in Tauri): a 1:1 loupe of the edited photo around the
// pointer, and a small crop of each face the core finds; a click on one zooms the photo to it. The renders, the face
// boxes and the zoom are `EditModel`'s; both rows keep their height, so nothing jumps when an image arrives.
import RawflowKit
import SwiftUI

struct CloseUpsFold: View {
    @Bindable var model: EditModel
    let tokens: Tokens
    @Environment(\.displayScale) private var scale

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Disclosure(title: "Close-ups", open: $model.closeupsOpen, tokens: tokens).font(.headline)
            if model.closeupsOpen {
                Toggle("Loupe", isOn: $model.loupeOn).toggleStyle(.switch).controlSize(.mini)
                if model.loupeOn { loupe }
                faces
            }
        }
        .padding(.horizontal, PanelView.rowPadding)
        .padding(.vertical, 4)
    }

    private var loupe: some View {
        ZStack {
            Rectangle().fill(tokens(.photoSurround))
            if let image = model.loupe {
                Image(decorative: image, scale: scale).resizable().scaledToFill()
            } else {
                Text("Move over the photo to look closer").foregroundStyle(tokens(.muted))
            }
        }
        .frame(width: EditModel.loupeSize.width, height: EditModel.loupeSize.height)
        .clipShape(.rect(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(tokens(.line), lineWidth: 1))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "Loupe, the photo at 100 % under the pointer"))
    }

    private var faces: some View {
        HStack(spacing: 4) {
            ForEach(model.faces) { face in
                Button { model.zoomToFace(face.id) } label: { tile(face) }
                    .ringButton(tokens, cornerRadius: 6)
                    .disabled(!model.canZoom)
                    .accessibilityLabel(Text(verbatim: "Face \(face.id + 1), zoom to it"))
            }
            if model.faces.isEmpty {
                Text(verbatim: model.facesKnown ? "No faces found" : "Looking for faces…")
                    .foregroundStyle(tokens(.muted))
            }
            Spacer(minLength: 0)
        }
        .frame(height: EditModel.faceSide)
    }

    private func tile(_ face: EditModel.CloseFace) -> some View {
        ZStack {
            Rectangle().fill(tokens(.surface))
            if let image = face.image { Image(decorative: image, scale: scale).resizable().scaledToFill() }
        }
        .frame(width: EditModel.faceSide, height: EditModel.faceSide)
        .clipShape(.rect(cornerRadius: 6))
        .contentShape(.rect)
    }
}
