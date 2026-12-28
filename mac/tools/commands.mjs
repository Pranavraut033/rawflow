// SPDX-License-Identifier: GPL-3.0-or-later
// The Swift half of S14 §2.10 items 4-5 that quicktype cannot do. Plain Node, no package.
//
//   node commands.mjs prep <schema> <quicktype-input>
//     The schema's `definitions`, ready for quicktype: every `oneOf` enum (serde's tagged enums) and the JSON value
//     type become empty stubs, so quicktype names them but writes no struct of optionals for them, and every "any
//     JSON" schema (`true`) becomes a reference to the `JSON` stub.
//   node commands.mjs emit <schema> <quicktype-output> <Generated.swift> <Commands.swift>
//     Generated.swift: quicktype's output with the stubs taken out. Commands.swift: the JSON value type, the `oneOf`
//     enums as real Swift enums, `enum Command`, the `Calls` protocol with one typed method per command, and
//     `enum ServeEvent` with one case per event. Each file starts with the SPDX line and a header line holding the
//     SHA-256 of the schema file and of the file's own body below the header (S14-A12).
//
// quicktype 26.0.0 flattens an internally or adjacently tagged enum (`ControlKind`, `JobResult`, `Setting`) into one
// struct of optional fields, which lets an impossible value decode (S14 §6); hence the enums are generated here.
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const JSON_TYPE = "JSON";

const sha256 = (text) => createHash("sha256").update(text).digest("hex");
const fail = (why) => {
  console.error(`commands.mjs: ${why}`);
  process.exit(1);
};

/// A schema that says nothing about its value (`true`, `{}`, or only a description).
const isAny = (s) =>
  s === true || (s && typeof s === "object" && !Array.isArray(s) && Object.keys(s).every((k) => k === "description"));

/// Definitions written here instead of by quicktype: a top-level `oneOf` with no properties beside it. `ReplyLine`
/// has `id` beside its `oneOf`; quicktype writes it as `id` plus optional `ok` and `err`, which is what it is.
const enumNames = (defs) => Object.keys(defs).filter((n) => defs[n].oneOf && !defs[n].properties);

function anyToJson(s) {
  if (isAny(s)) return { $ref: `#/definitions/${JSON_TYPE}` };
  if (Array.isArray(s)) return s.map(anyToJson);
  if (s && typeof s === "object") {
    const out = {};
    for (const [k, v] of Object.entries(s)) out[k] = k === "enum" || k === "required" ? v : anyToJson(v);
    return out;
  }
  return s;
}

const STUB = { type: "object", additionalProperties: false };

function prep(schemaPath, outPath) {
  const schema = JSON.parse(readFileSync(schemaPath, "utf8"));
  const defs = anyToJson(schema.definitions);
  if (defs[JSON_TYPE]) fail(`the schema defines ${JSON_TYPE}, the name of the JSON value type`);
  for (const n of enumNames(schema.definitions)) defs[n] = STUB;
  defs[JSON_TYPE] = STUB;
  writeFileSync(outPath, JSON.stringify({ $schema: schema.$schema, definitions: defs }, null, 2) + "\n");
}

// ---------- Swift names and types ----------

const KEYWORDS = new Set(
  ("associatedtype class deinit enum extension fileprivate func import init inout internal let open operator private " +
    "precedencegroup protocol public rethrows static struct subscript typealias var break case catch continue default " +
    "defer do else fallthrough for guard if in repeat return throw switch where while Any as await false is nil self " +
    "Self super throws true try Type Protocol").split(" "),
);
const escape = (name) => (KEYWORDS.has(name) ? `\`${name}\`` : name);
/// An argument label at a call needs escaping only for these three.
const argLabel = (key) => (["inout", "var", "let"].includes(camel(key)) ? `\`${camel(key)}\`` : camel(key));
/// `split_tone` → `splitTone`, `LongEdge` → `longEdge`, `library_migrate_v1` → `libraryMigrateV1`.
const camel = (s) =>
  s
    .split("_")
    .filter(Boolean)
    .map((w, i) => (i === 0 ? w[0].toLowerCase() + w.slice(1) : w[0].toUpperCase() + w.slice(1)))
    .join("");
const refName = (s) => s.$ref.replace("#/definitions/", "");

/// The Swift type of a schema. `names` maps a definition to the name quicktype gave it (`IpcError` → `IPCError`).
function swiftType(s, names, where) {
  if (isAny(s)) return JSON_TYPE;
  if (s.$ref) return names(refName(s), where);
  if (s.anyOf && s.anyOf.length === 2 && s.anyOf.some((b) => b.type === "null")) {
    return swiftType(s.anyOf.find((b) => b.type !== "null"), names, where) + "?";
  }
  if (Array.isArray(s.type)) {
    const rest = s.type.filter((t) => t !== "null");
    if (rest.length !== 1 || s.type.length !== 2) fail(`${where}: type ${JSON.stringify(s.type)}`);
    return swiftType({ ...s, type: rest[0] }, names, where) + "?";
  }
  switch (s.type) {
    case "string":
      return "String";
    case "boolean":
      return "Bool";
    case "integer":
      return "Int";
    case "number":
      return "Double";
    case "array":
      // ponytail: a tuple (`items` is a list) has no Codable Swift form; it stays JSON. Only commands outside the
      // first slice (`auto_reason_parts`) answer one.
      if (Array.isArray(s.items)) return `[${JSON_TYPE}]`;
      return `[${swiftType(s.items, names, where)}]`;
    case "object":
      if (s.additionalProperties && !s.properties) return `[String: ${swiftType(s.additionalProperties, names, where)}]`;
  }
  fail(`${where}: no Swift type for ${JSON.stringify(s)}`);
}

// ---------- the oneOf enums ----------

const fieldsOf = (obj, skip) =>
  Object.keys(obj.properties ?? {})
    .filter((k) => k !== skip)
    .map((k) => ({ key: k, schema: obj.properties[k], optional: !(obj.required ?? []).includes(k) }));

/// The cases of a `oneOf`: `unit` (a string), `tagged` (an object with a constant tag key; serde's internal and
/// adjacent tagging are the same shape here, adjacent having one field `value`), `newtype` or `struct` (an object
/// with one key, serde's external tagging). Any other shape stops generation.
function casesOf(name, def) {
  const objects = def.oneOf.filter((b) => b.type === "object");
  const tagKey = ["kind", "key", "type"].find(
    (k) => objects.length > 0 && objects.every((b) => b.properties?.[k]?.enum?.length === 1),
  );
  const cases = [];
  for (const b of def.oneOf) {
    if (b.type === "string" && Array.isArray(b.enum)) {
      for (const v of b.enum) cases.push({ kind: "unit", tag: v });
    } else if (b.type === "object" && tagKey) {
      cases.push({ kind: "tagged", tag: b.properties[tagKey].enum[0], fields: fieldsOf(b, tagKey) });
    } else if (b.type === "object" && Object.keys(b.properties ?? {}).length === 1 && b.required?.length === 1) {
      const tag = b.required[0];
      const payload = b.properties[tag];
      if (payload.type === "object" && payload.properties && !payload.$ref) {
        cases.push({ kind: "struct", tag, fields: fieldsOf(payload) });
      } else {
        cases.push({ kind: "newtype", tag, payload });
      }
    } else {
      fail(`${name}: a oneOf branch of unknown shape: ${JSON.stringify(b)}`);
    }
  }
  if (tagKey && cases.some((c) => c.kind !== "tagged")) fail(`${name}: tagged and untagged branches mixed`);
  return { tagKey, cases };
}

function emitEnum(name, def, names) {
  const { tagKey, cases } = casesOf(name, def);
  const where = (c, f) => `${name}.${c.tag}${f ? "." + f.key : ""}`;
  const typed = (c) =>
    c.fields.map((f) => {
      const t = swiftType(f.schema, names, where(c, f));
      return { ...f, label: escape(camel(f.key)), type: f.optional && !t.endsWith("?") ? t + "?" : t };
    });
  const out = [];
  if (def.description) for (const l of def.description.split("\n")) out.push(`/// ${l}`.trimEnd());
  out.push(`public enum ${name}: Codable, Hashable, Sendable {`);
  for (const c of cases) {
    const caseName = escape(camel(c.tag));
    if (c.kind === "unit") out.push(`    case ${caseName}`);
    else if (c.kind === "newtype") out.push(`    case ${caseName}(${swiftType(c.payload, names, where(c))})`);
    else if (c.fields.length === 0) out.push(`    case ${caseName}`);
    else out.push(`    case ${caseName}(${typed(c).map((f) => `${f.label}: ${f.type}`).join(", ")})`);
  }
  const decodeField = (f, box) =>
    f.type.endsWith("?")
      ? `try ${box}.decodeIfPresent(${f.type.replace(/\?$/, "")}.self, forKey: WireKey("${f.key}"))`
      : `try ${box}.decode(${f.type}.self, forKey: WireKey("${f.key}"))`;
  const ctor = (c, box) =>
    `.${escape(camel(c.tag))}(${typed(c).map((f) => `${argLabel(f.key)}: ${decodeField(f, box)}`).join(", ")})`;
  const binds = (c) => typed(c).map((f) => `let ${escape(camel(f.key))}`).join(", ");

  // Decoding.
  out.push("", "    public init(from decoder: any Decoder) throws {");
  if (tagKey) {
    out.push("        let c = try decoder.container(keyedBy: WireKey.self)");
    out.push(`        switch try c.decode(String.self, forKey: WireKey("${tagKey}")) {`);
    for (const c of cases) {
      const rhs = c.fields.length === 0 ? `.${escape(camel(c.tag))}` : ctor(c, "c");
      out.push(`        case "${c.tag}": self = ${rhs}`);
    }
    out.push(`        case let other: throw WireKey.unknown(other, in: c, for: "${tagKey}")`);
    out.push("        }");
  } else {
    const units = cases.filter((c) => c.kind === "unit");
    if (units.length > 0) {
      out.push("        if let s = try? decoder.singleValueContainer().decode(String.self) {");
      out.push("            switch s {");
      for (const c of units) out.push(`            case "${c.tag}": self = .${escape(camel(c.tag))}`);
      out.push(
        `            default: throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "unknown ${name} \\(s)"))`,
      );
      out.push("            }", "            return", "        }");
    }
    out.push("        let c = try decoder.container(keyedBy: WireKey.self)");
    for (const c of cases.filter((c) => c.kind !== "unit")) {
      out.push(`        if c.contains(WireKey("${c.tag}")) {`);
      if (c.kind === "newtype") {
        const t = swiftType(c.payload, names, where(c));
        out.push(`            self = .${escape(camel(c.tag))}(try c.decode(${t}.self, forKey: WireKey("${c.tag}")))`);
      } else {
        out.push(`            let n = try c.nestedContainer(keyedBy: WireKey.self, forKey: WireKey("${c.tag}"))`);
        out.push(`            self = ${ctor(c, "n")}`);
      }
      out.push("            return", "        }");
    }
    out.push(
      `        throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "no ${name} case"))`,
    );
  }
  out.push("    }");

  // Encoding. An absent optional is written as `null`, as serde writes `None`.
  out.push("", "    public func encode(to encoder: any Encoder) throws {");
  if (cases.some((c) => c.kind !== "unit")) {
    out.push("        switch self {");
  } else {
    out.push("        var s = encoder.singleValueContainer()", "        switch self {");
  }
  for (const c of cases) {
    const caseName = escape(camel(c.tag));
    if (c.kind === "unit") {
      const s = cases.some((x) => x.kind !== "unit") ? "var s = encoder.singleValueContainer(); " : "";
      out.push(`        case .${caseName}: ${s}try s.encode("${c.tag}")`);
    } else if (c.kind === "newtype") {
      out.push(`        case .${caseName}(let v):`);
      out.push("            var c = encoder.container(keyedBy: WireKey.self)");
      out.push(`            try c.encode(v, forKey: WireKey("${c.tag}"))`);
    } else {
      const fields = typed(c);
      out.push(fields.length === 0 ? `        case .${caseName}:` : `        case .${caseName}(${binds(c)}):`);
      out.push("            var c = encoder.container(keyedBy: WireKey.self)");
      let box = "c";
      if (tagKey) {
        out.push(`            try c.encode("${c.tag}", forKey: WireKey("${tagKey}"))`);
      } else {
        out.push(`            var n = c.nestedContainer(keyedBy: WireKey.self, forKey: WireKey("${c.tag}"))`);
        box = "n";
      }
      for (const f of fields) out.push(`            try ${box}.encode(${escape(camel(f.key))}, forKey: WireKey("${f.key}"))`);
    }
  }
  out.push("        }", "    }", "}");
  return out.join("\n");
}

// ---------- emit ----------

/// Takes the stubs out of quicktype's output; each must be there exactly once, so a quicktype change fails here.
function cleanQuicktype(text, stubs) {
  const start = text.indexOf("import Foundation");
  if (start < 0) fail("quicktype output has no `import Foundation`");
  let body = text.slice(start);
  // quicktype's note on JSONAny: no type here uses it, the JSON value type replaces it.
  body = body.replaceAll(
    "//\n// Hashable or Equatable:\n// The compiler will not be able to synthesize the implementation of Hashable or Equatable\n" +
      "// for types that require the use of JSONAny, nor will the implementation of Hashable be\n" +
      "// synthesized for types that have collections (such as arrays or dictionaries).\n\n",
    "",
  );
  for (const n of stubs) {
    const re = new RegExp(
      `// MARK: - ${n}\\npublic struct ${n}: Codable, Hashable, Sendable \\{\\n\\n    public init\\(\\) \\{\\n    \\}\\n\\}\\n\\n?`,
      "g",
    );
    const found = body.match(re)?.length ?? 0;
    if (found !== 1) fail(`quicktype stub ${n} found ${found} times`);
    body = body.replace(re, "");
  }
  if (/JSONAny|JSONNull/.test(body)) fail("quicktype wrote JSONAny or JSONNull; an any-schema was missed");
  // An optional argument may be left out, so a field added to a request breaks no caller.
  body = body.replace(/^    public init\(.*\) \{$/gm, (l) => l.replace(/\?(?=[,)])/g, "? = nil"));
  return body.trimEnd() + "\n";
}

function withHeader(schemaHash, body) {
  return (
    "// SPDX-License-Identifier: GPL-3.0-or-later\n" +
    `// Generated by mac/tools/gen.sh from mac/schema/rawflow.schema.json; do not edit. schema-sha256 ${schemaHash} body-sha256 ${sha256(body)}\n` +
    body
  );
}

const JSON_VALUE = `/// Any JSON value: \`serde_json::Value\` on the Rust side. The edit document stays in this form: the client sets
/// values by S01 path and never models the document (S10 Q5). Integers and doubles are kept apart so \`v: 2\` goes
/// back as an integer.
public enum JSON: Codable, Hashable, Sendable {
    case null
    case bool(Bool)
    case int(Int64)
    case double(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])

    public init(from decoder: any Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() {
            self = .null
        } else if let b = try? c.decode(Bool.self) {
            self = .bool(b)
        } else if let i = try? c.decode(Int64.self) {
            self = .int(i)
        } else if let d = try? c.decode(Double.self) {
            self = .double(d)
        } else if let s = try? c.decode(String.self) {
            self = .string(s)
        } else if let a = try? c.decode([JSON].self) {
            self = .array(a)
        } else {
            self = .object(try c.decode([String: JSON].self))
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let b): try c.encode(b)
        case .int(let i): try c.encode(i)
        case .double(let d): try c.encode(d)
        case .string(let s): try c.encode(s)
        case .array(let a): try c.encode(a)
        case .object(let o): try c.encode(o)
        }
    }
}

/// A coding key by name, for the enums below.
struct WireKey: CodingKey {
    let stringValue: String
    var intValue: Int? { nil }
    init(_ name: String) { stringValue = name }
    init?(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { nil }

    static func unknown(_ tag: String, in c: KeyedDecodingContainer<WireKey>, for key: String) -> DecodingError {
        .dataCorruptedError(forKey: WireKey(key), in: c, debugDescription: "unknown tag \\(tag)")
    }
}`;

function emit(schemaPath, qtPath, generatedPath, commandsPath) {
  const schemaText = readFileSync(schemaPath, "utf8");
  const schema = JSON.parse(schemaText);
  const defs = schema.definitions;
  const enums = enumNames(defs);
  const generated = cleanQuicktype(readFileSync(qtPath, "utf8"), [...enums, JSON_TYPE]);

  // The names quicktype declared; a definition it renamed is found case-blind (`IpcError` → `IPCError`).
  const declared = new Set([...generated.matchAll(/^public (?:struct|enum|typealias) (\w+)/gm)].map((m) => m[1]));
  for (const n of [...enums, JSON_TYPE]) declared.add(n);
  const byLower = new Map([...declared].map((n) => [n.toLowerCase(), n]));
  const names = (def, where) => {
    if (declared.has(def)) return def;
    const found = byLower.get(def.toLowerCase());
    if (!found) fail(`${where}: ${def} is not declared in Generated.swift or Commands.swift`);
    return found;
  };

  const out = ["import Foundation", "", JSON_VALUE];
  out.push("", "// MARK: - The serde-tagged enums (S14 §2.10 item 5)");
  for (const n of enums) out.push("", emitEnum(n, defs[n], names));

  // Commands.
  const commands = Object.keys(schema.commands).sort();
  out.push("", "// MARK: - Commands (S14 §2.10 item 4)", "");
  out.push("/// Every command serve answers; the raw value is its name on the wire.");
  out.push("public enum Command: String, CaseIterable, Sendable {");
  for (const c of commands) out.push(`    case ${escape(camel(c))} = "${c}"`);
  out.push("}");
  out.push(
    "",
    "/// What a client of serve provides; the typed methods below are built on these three. A Quick row answers its",
    "/// `ok`, a Job row its `JobId` (its result comes in `job_done`), and a Raw row hands the message id to its request",
    "/// as `request_id` and answers what the client makes of the `FrameRef`.",
    "public protocol Calls: Sendable {",
    "    associatedtype Frames: Sendable",
    "    func quick<Req: Encodable & Sendable, Res: Decodable & Sendable>(_ cmd: Command, _ req: Req) async throws -> Res",
    "    func job<Req: Encodable & Sendable>(_ cmd: Command, _ req: Req) async throws -> JobId",
    "    func raw<Req: Encodable & Sendable>(_ cmd: Command, _ req: @escaping @Sendable (Int) -> Req) async throws -> Frames",
    "}",
    "",
    "extension Calls {",
  );
  for (const c of commands) {
    const row = schema.commands[c];
    const fn = escape(camel(c));
    const where = `command ${c}`;
    const req = row.req === null ? null : swiftType(row.req, names, where);
    const arg = req === null ? "JSON.null" : "req";
    let sig;
    let call;
    if (row.kind === "raw") {
      if (req === null) fail(`${where}: a Raw row with no request`);
      sig = `(_ req: @escaping @Sendable (Int) -> ${req}) async throws -> Frames`;
      call = `try await raw(.${fn}, req)`;
    } else if (row.kind === "job") {
      sig = `(${req === null ? "" : `_ req: ${req}`}) async throws -> JobId`;
      call = `try await job(.${fn}, ${arg})`;
    } else if (row.res?.type === "null") {
      sig = `(${req === null ? "" : `_ req: ${req}`}) async throws`;
      call = `let _: JSON = try await quick(.${fn}, ${arg})`;
    } else {
      sig = `(${req === null ? "" : `_ req: ${req}`}) async throws -> ${swiftType(row.res, names, where)}`;
      call = `try await quick(.${fn}, ${arg})`;
    }
    out.push(`    public func ${fn}${sig} { ${call} }`);
  }
  out.push("}");

  // Events.
  const events = Object.keys(schema.events).sort();
  out.push("", "// MARK: - Events (S09 §3.5, plus `serve_ready`)", "");
  out.push("/// An event line, `{\"event\": name, \"payload\": …}`, decoded by its name into its payload type.");
  out.push("public enum ServeEvent: Codable, Hashable, Sendable {");
  const payload = (e) => swiftType(schema.events[e], names, `event ${e}`);
  for (const e of events) out.push(`    case ${escape(camel(e))}(${payload(e)})`);
  out.push("", "    public init(from decoder: any Decoder) throws {");
  out.push("        let c = try decoder.container(keyedBy: WireKey.self)");
  out.push('        let p = WireKey("payload")');
  out.push('        switch try c.decode(String.self, forKey: WireKey("event")) {');
  for (const e of events) out.push(`        case "${e}": self = .${escape(camel(e))}(try c.decode(${payload(e)}.self, forKey: p))`);
  out.push('        case let other: throw WireKey.unknown(other, in: c, for: "event")');
  out.push("        }", "    }");
  out.push("", "    public func encode(to encoder: any Encoder) throws {");
  out.push("        var c = encoder.container(keyedBy: WireKey.self)");
  out.push('        let p = WireKey("payload")');
  out.push("        switch self {");
  for (const e of events) {
    out.push(`        case .${escape(camel(e))}(let v):`);
    out.push(`            try c.encode("${e}", forKey: WireKey("event"))`);
    out.push("            try c.encode(v, forKey: p)");
  }
  out.push("        }", "    }", "}");

  const schemaHash = sha256(schemaText);
  writeFileSync(generatedPath, withHeader(schemaHash, generated));
  writeFileSync(commandsPath, withHeader(schemaHash, out.join("\n") + "\n"));
}

const [mode, ...args] = process.argv.slice(2);
if (mode === "prep" && args.length === 2) prep(...args);
else if (mode === "emit" && args.length === 4) emit(...args);
else fail("usage: commands.mjs prep <schema> <out> | emit <schema> <quicktype.swift> <Generated.swift> <Commands.swift>");
