// SPDX-License-Identifier: GPL-3.0-or-later
// S14-A37: a source lint over the app and RawflowKit (read through #filePath). Text from data is drawn verbatim,
// the app makes no network request and writes no file, colours come from tokens, and glass lives in Chrome.swift. In the
// app's views, sizes, corners and motion come from the kit (`design/BRAND.md`).
import Foundation
import Testing

/// One rule: a pattern that must not appear, and the file names where it may.
private struct Rule {
    let name: String
    let pattern: String
    var allowedIn: Set<String> = []
    /// Checked in `Sources/Rawflow` only.
    var appOnly = false
}

/// The files that make up the kit: they hold the sizes and the animations the views ask for.
private let kit: Set<String> = [
    "Kit.swift", "KitButtons.swift", "KitLoading.swift", "Motion.swift", "Chrome.swift", "Focus.swift",
]

private let rules: [Rule] = [
    // `Text(` whose first argument is not a string literal or `verbatim:`.
    Rule(name: "Text( not a literal or verbatim:", pattern: #"\bText\((?!\s*"|\s*verbatim:)"#),
    Rule(name: "network", pattern: #"\b(URLSession|NWConnection|URLRequest)\b"#),
    Rule(name: "file write", pattern: #"\.write\(to:|FileManager\.default\.createFile|createDirectory"#),
    Rule(name: "colour literal", pattern: #"Color\(red:|#colorLiteral"#),
    Rule(name: "glass outside Chrome.swift", pattern: #"\.glassEffect\(|Material"#, allowedIn: ["Chrome.swift"]),
    Rule(name: "literal font size", pattern: #"\.system\(size:\s*\d"#, allowedIn: kit, appOnly: true),
    Rule(name: "literal corner radius", pattern: #"cornerRadius:\s*\d"#, allowedIn: kit, appOnly: true),
    Rule(name: "bare withAnimation", pattern: #"\bwithAnimation\s*[({]"#, allowedIn: kit, appOnly: true),
    Rule(name: "bare .animation(", pattern: #"\.animation\("#, allowedIn: kit, appOnly: true),
]

/// `file:line: rule` for every match. Line comments are skipped: the rules are about code.
/// ponytail: the comment cut is the first `//` on the line, so code after a string holding `//` is not checked.
private func violations(in source: String, file: String, app: Bool = true) throws -> [String] {
    var found: [String] = []
    for rule in rules where !rule.allowedIn.contains(file) && (app || !rule.appOnly) {
        let regex = try NSRegularExpression(pattern: rule.pattern)
        for (number, line) in source.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
            let code = String(line.split(separator: "//", maxSplits: 1, omittingEmptySubsequences: false).first ?? "")
            if regex.firstMatch(in: code, range: NSRange(code.startIndex..., in: code)) != nil {
                found.append("\(file):\(number + 1): \(rule.name)")
            }
        }
    }
    return found
}

@Test
func s14_a37_source_rules() throws {
    // Each pattern in a temp file fails the lint, naming the file and line.
    let bad: [(String, String)] = [
        ("Bad.swift", "let t = Text(name)"),
        ("Bad.swift", "let t = Text(item.label + \"x\")"),
        ("Bad.swift", "let s = URLSession.shared"),
        ("Bad.swift", "let c = NWConnection(host: h, port: p, using: .tcp)"),
        ("Bad.swift", "var r = URLRequest(url: u)"),
        ("Bad.swift", "try data.write(to: url)"),
        ("Bad.swift", "FileManager.default.createFile(atPath: p, contents: nil)"),
        ("Bad.swift", "try fm.createDirectory(at: u, withIntermediateDirectories: true)"),
        ("Bad.swift", "let c = Color(red: 1, green: 0, blue: 0)"),
        ("Bad.swift", "let c = #colorLiteral(red: 1, green: 0, blue: 0, alpha: 1)"),
        ("Bad.swift", "view.glassEffect(.regular)"),
        ("Bad.swift", "view.background(.regularMaterial)"),
        ("Bad.swift", "text.font(.system(size: 13))"),
        ("Bad.swift", "RoundedRectangle(cornerRadius: 6)"),
        ("Bad.swift", "withAnimation(.easeOut) { open = true }"),
        ("Bad.swift", "withAnimation { open = true }"),
        ("Bad.swift", "view.animation(.easeOut, value: open)"),
    ]
    let temp = FileManager.default.temporaryDirectory.appendingPathComponent("rawflow-lint-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: temp, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: temp) }
    for (name, line) in bad {
        let url = temp.appendingPathComponent(name)
        try "import SwiftUI\n\(line)\n".write(to: url, atomically: true, encoding: .utf8)
        let found = try violations(in: String(contentsOf: url, encoding: .utf8), file: name)
        #expect(found.count == 1 && found.first?.hasPrefix("\(name):2: ") == true, "\(line): \(found)")
    }

    // What the rules allow: literals, verbatim text, TextField, sRGB token colours, glass in Chrome.swift.
    let fine = """
        Text("History")
        Text(verbatim: item.name)
        TextField(text: $typed) { Text(verbatim: label) }
        Color(.sRGB, red: 0.1, green: 0.1, blue: 0.1)
        // Text(name) in a comment is not code
        """
    #expect(try violations(in: fine, file: "Fine.swift").isEmpty)
    let motion = "withAnimation(a) {}\nview.animation(a, value: v)\ncornerRadius: 0"
    #expect(try violations(in: motion, file: "Motion.swift").isEmpty)
    #expect(try violations(in: motion, file: "Other.swift", app: false).isEmpty)
    #expect(try violations(in: "view.glassEffect(.regular)\n.regularMaterial", file: "Chrome.swift").isEmpty)

    // The real sources pass.
    var root = URL(fileURLWithPath: #filePath)
    for _ in 0..<3 { root.deleteLastPathComponent() }  // mac/
    var checked = 0
    var found: [String] = []
    for folder in ["Sources/Rawflow", "Sources/RawflowKit"] {
        let dir = root.appendingPathComponent(folder)
        let files = try #require(FileManager.default.enumerator(at: dir, includingPropertiesForKeys: nil))
        for case let url as URL in files where url.pathExtension == "swift" {
            found += try violations(
                in: String(contentsOf: url, encoding: .utf8), file: url.lastPathComponent,
                app: folder == "Sources/Rawflow")
            checked += 1
        }
    }
    #expect(checked >= 10)
    #expect(found.isEmpty, "\(found)")
}
