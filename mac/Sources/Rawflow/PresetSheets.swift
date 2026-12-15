// SPDX-License-Identifier: GPL-3.0-or-later
// The Presets dialogs (Tauri `presets/SaveDialog.tsx`, `ImportDialog.tsx`, `ShareDialog.tsx`, `CreditCard.tsx`):
// Save as preset, Import with the credit shown before anything is installed, Share as code, QR image or file, and
// the credit card. Text from data uses `Text(verbatim:)`; every call is `PresetsModel`'s.
import AppKit
import CoreImage.CIFilterBuiltins
import RawflowKit
import SwiftUI
import UniformTypeIdentifiers
// Named one by one: the generated `View` (`preview::View`) and `Group` would hide SwiftUI's.
import struct RawflowProtocol.Credit
import struct RawflowProtocol.CreditLink
import enum RawflowProtocol.ExportKind
import enum RawflowProtocol.Group
import struct RawflowProtocol.ImportedReply
import struct RawflowProtocol.PresetEntry

private func line(_ text: String, _ color: Color) -> some View {
    Label { Text(verbatim: text) } icon: { Image(systemName: "exclamationmark.triangle") }.foregroundStyle(color)
}

/// An unknown extension has no type: the panel then takes any file.
private func fileType(_ ext: String) -> UTType? { UTType(filenameExtension: ext) }

// MARK: Credit

/// The credit view of S06 item 13: plain text only. A link is a button only when the core says it is clickable;
/// clicking asks first, and Cancel is what Return answers (S06-A44).
struct CreditCardView: View {
    let credit: Credit
    let tokens: Tokens
    let model: PresetsModel
    @State private var asked: CreditLink?
    @State private var failure: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Credit").bold()
            if let text = credit.description, !text.isEmpty { Text(verbatim: text) }
            if credit.authors.isEmpty { Text("No author is named.") }
            ForEach(Array(credit.authors.enumerated()), id: \.offset) { _, author in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "By \(author.name)" + (author.role.map { " (\($0))" } ?? ""))
                    ForEach(Array(author.links.enumerated()), id: \.offset) { _, link in
                        if link.clickable {
                            Button { asked = link } label: { Text(verbatim: link.url) }.buttonStyle(.link)
                        } else {
                            Text(verbatim: link.url).foregroundStyle(tokens(.muted))
                        }
                    }
                }
            }
            Text(verbatim: "Licence: " + (credit.license ?? "none stated"))
            Text(verbatim: (credit.verified == "Verified by rawflow" ? "✓ " : "⚠ ") + credit.verified)
            if !credit.lineage.isEmpty {
                Text("Based on:")
                ForEach(Array(credit.lineage.enumerated()), id: \.offset) { _, l in Text(verbatim: "• " + l) }
            }
            if let failure { line(failure, tokens(.danger)) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(8)
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(tokens(.line), lineWidth: 1))
        .alert("Open link?", isPresented: Binding(get: { asked != nil }, set: { if !$0 { asked = nil } }), presenting: asked) {
            link in
            Button("Cancel", role: .cancel) {}.keyboardShortcut(.defaultAction)
            Button("Open") { failure = model.open(link) }
        } message: { link in
            Text(verbatim: "Open \(link.url) in your browser?")
        }
    }
}

// MARK: Save

/// Save as preset (S06 item 7): the open photo's look, by group, becomes a new user preset. `docJson` is the edit
/// document; `activeId` the preset it uses, if any (then "Current preset and its strength" can be kept).
struct SaveSheet: View {
    let model: PresetsModel
    let tokens: Tokens
    let docJson: String
    let activeId: String?
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var withPreset: Bool
    @State private var on: Set<Group> = [.light, .colour, .detail, .effects]
    @State private var error: String?
    @State private var busy = false

    private static let groups: [(Group, String)] = [
        (.light, "Light (exposure, contrast, tone, curve)"),
        (.colour, "Colour (saturation, vibrance, colour mixer, split tone, mono)"),
        (.detail, "Detail"), (.effects, "Effects"),
    ]

    init(model: PresetsModel, tokens: Tokens, docJson: String, activeId: String?) {
        self.model = model
        self.tokens = tokens
        self.docJson = docJson
        self.activeId = activeId
        _withPreset = State(initialValue: activeId != nil)
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Save as preset").font(.headline)
            TextField("Name", text: $name)
                .onChange(of: name) { if name.count > 60 { name = String(name.prefix(60)) } }
                .onSubmit(save)
            VStack(alignment: .leading, spacing: 6) {
                Text("Include").foregroundStyle(tokens(.muted))
                ForEach(Self.groups, id: \.0) { group, label in
                    Toggle(isOn: Binding(get: { on.contains(group) }, set: { if $0 { on.insert(group) } else { on.remove(group) } })) {
                        Text(verbatim: label)
                    }
                }
                Toggle("Current preset and its strength", isOn: $withPreset).disabled(activeId == nil)
            }
            Text(verbatim: "White balance, crop, rotate and lens are never saved in a preset. Author: \(model.author) (change in Settings).")
                .foregroundStyle(tokens(.muted))
            if let error { line(error, tokens(.danger)) }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save", action: save).keyboardShortcut(.defaultAction).disabled(busy || trimmed.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 440)
    }

    private func save() {
        guard !busy, !trimmed.isEmpty else { return }
        error = nil
        busy = true
        let picked = Self.groups.map(\.0).filter(on.contains)
        Task {
            error = await model.save(
                name: trimmed, groups: picked, docJson: docJson, source: withPreset ? activeId : nil)
            busy = false
            if error == nil { dismiss() }
        }
    }
}

// MARK: Import

/// Import (S06 items 10-13): a pasted code or a chosen file or QR image, then the credit, then "Add preset".
/// Nothing is installed before "Add preset" (S06-A43).
struct ImportSheet: View {
    let model: PresetsModel
    let tokens: Tokens
    @Environment(\.dismiss) private var dismiss
    @State private var fromFile = false
    @State private var code = ""
    @State private var found: ImportedReply?
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let found { confirm(found) } else { choose }
            if let error { line(error, tokens(.danger)) }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                if let found {
                    Button("Add preset") { add(found) }.keyboardShortcut(.defaultAction).disabled(busy)
                } else if !fromFile {
                    Button("Continue", action: fromCode).keyboardShortcut(.defaultAction)
                        .disabled(busy || code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .padding(20)
        .frame(width: 460)
    }

    @ViewBuilder private func confirm(_ found: ImportedReply) -> some View {
        Text(verbatim: "Add \"\(found.credit.name)\"?").font(.headline)
        CreditCardView(credit: found.credit, tokens: tokens, model: model)
        Text("If its id is taken by a different preset, it is added under a new id; the name stays.")
            .foregroundStyle(tokens(.muted))
    }

    @ViewBuilder private var choose: some View {
        Text("Import a preset").font(.headline)
        Picker("Import from", selection: Binding(get: { fromFile }, set: { fromFile = $0; error = nil })) {
            Text("Paste code").tag(false)
            Text("Choose file or QR image…").tag(true)
        }
        .labelsHidden().pickerStyle(.segmented)
        if fromFile {
            Text("Choose a .rawflowpreset file, or a PNG or JPEG image with a preset QR code.")
            HStack { Button("Choose file…", action: pick).disabled(busy) }
        } else {
            Text("Paste an RF1. code here")
            TextEditor(text: $code)
                .font(.system(.body, design: .monospaced))
                .frame(height: 90)
                .scrollContentBackground(.hidden)
                .padding(4)
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(tokens(.line), lineWidth: 1))
        }
    }

    private func fromCode() {
        run { found = try await model.found(code: code) }
    }

    private func pick() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [fileType("rawflowpreset"), .json, .png, .jpeg].compactMap { $0 }
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        run { found = try await model.found(path: path) }
    }

    private func run(_ work: @escaping () async throws -> Void) {
        error = nil
        busy = true
        Task {
            do { try await work() } catch { self.error = PresetsModel.errorText(error) }
            busy = false
        }
    }

    private func add(_ found: ImportedReply) {
        guard !busy else { return }
        error = nil
        busy = true
        Task {
            error = await model.install(found)
            busy = false
            if error == nil { dismiss() }
        }
    }
}

// MARK: Share

/// Share (S06 items 10-12): one dialog, three tabs. The file and the QR image are written by the core's
/// share-export; an existing target asks to replace, then retries with `overwrite`.
struct ShareSheet: View {
    enum Tab: Hashable { case code, qr, file }

    let model: PresetsModel
    let tokens: Tokens
    let preset: PresetEntry
    @Environment(\.dismiss) private var dismiss
    @State private var tab = Tab.code
    @State private var code: String?
    @State private var codeError: String?
    @State private var qr: CGImage?
    @State private var error: String?
    @State private var saved: String?
    @State private var replace: (path: String, kind: ExportKind)?
    @State private var copied = false
    @State private var busy = false

    private static let qrPx = 768
    private var stem: String { PresetsModel.fileStem(preset.name) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(verbatim: "Share \"\(preset.name)\"").font(.headline)
            Picker("Share as", selection: Binding(get: { tab }, set: { go($0) })) {
                Text("Code").tag(Tab.code)
                Text("QR code").tag(Tab.qr)
                Text("File").tag(Tab.file)
            }
            .labelsHidden().pickerStyle(.segmented)
            switch tab {
            case .code: codeTab
            case .qr: qrTab
            case .file: fileTab
            }
            if let replace {
                VStack(alignment: .leading, spacing: 6) {
                    line("A file with this name already exists.", tokens(.warning))
                    HStack {
                        Button("Cancel") { self.replace = nil }
                        Button("Replace") { write(replace.path, replace.kind, overwrite: true) }.disabled(busy)
                    }
                }
            }
            if let error { line(error, tokens(.danger)) }
            if let saved { Label { Text(verbatim: "Saved \(saved)") } icon: { Image(systemName: "checkmark") } }
            HStack {
                Spacer()
                Button("Close") { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 440)
        .task {
            // The code is the preset's text through the core; a preset with a LUT has none (file only).
            guard !preset.hasLut else { return }
            do {
                let text = try await model.code(of: preset.id)
                code = text
                qr = Self.qr(text)
            } catch {
                codeError = PresetsModel.errorText(error)
            }
        }
    }

    @ViewBuilder private var codeTab: some View {
        if preset.hasLut {
            Text(verbatim: PresetsModel.lutText)
        } else {
            Text("Anyone with rawflow can paste this code with Import… → Paste code.")
            if let codeError {
                line(codeError, tokens(.danger))
            } else if let code {
                Text(verbatim: code).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
                    .lineLimit(6)
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .overlay(RoundedRectangle(cornerRadius: 6).stroke(tokens(.line), lineWidth: 1))
            } else {
                HStack { ProgressView().controlSize(.small); Text("Making the code…") }
            }
            HStack {
                Button("Copy code", action: copy).disabled(code == nil)
                if copied { Label("Copied", systemImage: "checkmark").foregroundStyle(tokens(.success)) }
            }
        }
    }

    @ViewBuilder private var qrTab: some View {
        if preset.hasLut {
            Text(verbatim: PresetsModel.lutText)
        } else {
            Text("Scan or drop this image into rawflow's Import… to add the preset.")
            if let qr {
                Image(decorative: qr, scale: 1).interpolation(.none).resizable().frame(width: 160, height: 160)
                    .accessibilityLabel(Text(verbatim: "QR code for \(preset.name)"))
            } else if code != nil {
                // ponytail: drawn here from the core's code with CoreImage; serve has no `share_qr_png`
                // (NOT_IN_SERVE). The alternative is a serve form of it and showing the PNG it returns.
                line("This preset is too detailed for a QR code. Share the code or the file.", tokens(.warning))
            } else if codeError == nil {
                HStack { ProgressView().controlSize(.small); Text("Making the code…") }
            }
            HStack { Button("Save image…") { choose(.qrPng(px: Self.qrPx)) }.disabled(busy) }
        }
    }

    @ViewBuilder private var fileTab: some View {
        Text(verbatim: "Saves \(stem).rawflowpreset" + (preset.hasLut ? " (with its LUT inside)." : "."))
        HStack { Button("Save file…") { choose(.file) }.disabled(busy) }
    }

    private func go(_ next: Tab) {
        tab = next
        error = nil
        saved = nil
        replace = nil
    }

    private func copy() {
        guard let code else { return }
        NSPasteboard.general.clearContents()
        copied = NSPasteboard.general.setString(code, forType: .string)
        if !copied { error = "The code could not be copied. Select it and copy it by hand." }
    }

    private func choose(_ kind: ExportKind) {
        error = nil
        saved = nil
        replace = nil
        let isFile = kind == .file
        let panel = NSSavePanel()
        panel.nameFieldStringValue = isFile ? "\(stem).rawflowpreset" : "\(stem).png"
        panel.allowedContentTypes = [isFile ? fileType("rawflowpreset") : .png].compactMap { $0 }
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        write(path, kind, overwrite: false)
    }

    private func write(_ path: String, _ kind: ExportKind, overwrite: Bool) {
        busy = true
        Task {
            do {
                try await model.export(preset.id, to: path, kind: kind, overwrite: overwrite)
                replace = nil
                saved = path
            } catch {
                if !overwrite && PresetsModel.exists(error) {
                    replace = (path, kind)
                } else {
                    replace = nil
                    self.error = PresetsModel.errorText(error)
                }
            }
            busy = false
        }
    }

    /// The QR of the code with its quiet zone, as one crisp image; nil when the code does not fit a QR code.
    private static func qr(_ text: String) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let out = filter.outputImage?.transformed(by: CGAffineTransform(scaleX: 8, y: 8)) else { return nil }
        let page = out.extent.insetBy(dx: -32, dy: -32)
        let white = CIImage(color: .white).cropped(to: page)
        return CIContext().createCGImage(out.composited(over: white), from: page)
    }
}
