// SPDX-License-Identifier: GPL-3.0-or-later
//! The serve wire types and envelope rules (S14 §2.3, §3.1, §3.7). One JSON object per line,
//! UTF-8, `\n`-terminated.
//!
//! The reader keeps a request's `id` whenever it can be read (an object whose `id` is a `u64` ≥ 1),
//! so a strict-parse failure still answers that `id`. Only a line with no readable `id`, or one
//! longer than [`MAX_LINE`], answers `id` 0, which is reserved for these (§2.3 item 4).

use std::io::{self, BufRead};
use std::path::PathBuf;

use rawflow_core::preview::Backend;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Serve's newest protocol version, reported as `serve_ready.protocol` (§2.3 item 5).
pub const PROTOCOL: u32 = 1;

/// Every protocol version serve reads, reported as `serve_ready.supported` (§2.3 item 5).
pub const SUPPORTED_PROTOCOLS: [u32; 1] = [PROTOCOL];

/// The longest request line serve reads, without its `\n` (§2.3 item 4).
pub const MAX_LINE: usize = 8 << 20;

/// A request line: `{"v":1,"id":7,"cmd":"library_state","req":{…}}` (§3.7). A command with no
/// request sends `"req":null`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub v: u32,
    pub id: u64,
    pub cmd: String,
    pub req: Value,
}

/// One reply on stdout: the request's `id` and exactly one of `ok` or `err` (§3.7).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ReplyLine {
    pub id: u64,
    #[serde(flatten)]
    #[cfg_attr(feature = "schema", schemars(schema_with = "reply_body_schema"))]
    pub body: ReplyBody,
}

/// Read by hand: serde's `flatten` would take a line holding both `ok` and `err` and drop one.
/// Exactly one of them must be present (§3.7, S14-A1); `"ok":null` is a present `ok`.
impl<'de> Deserialize<'de> for ReplyLine {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut line = serde_json::Map::<String, Value>::deserialize(d)?;
        let id = line
            .remove("id")
            .ok_or_else(|| D::Error::missing_field("id"))
            .and_then(|v| u64::deserialize(v).map_err(D::Error::custom))?;
        let body = match (line.remove("ok"), line.remove("err")) {
            (Some(ok), None) => ReplyBody::Ok(ok),
            (None, Some(err)) => {
                ReplyBody::Err(crate::error::IpcError::deserialize(err).map_err(D::Error::custom)?)
            }
            _ => {
                return Err(D::Error::custom(
                    "a reply line holds exactly one of `ok` or `err`",
                ))
            }
        };
        Ok(ReplyLine { id, body })
    }
}

/// [`ReplyBody`]'s derived schema without `additionalProperties: false` on its two branches: once
/// flattened beside `id`, that would refuse every reply. `oneOf` still allows exactly one of `ok`
/// or `err`.
#[cfg(feature = "schema")]
fn reply_body_schema(g: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
    use schemars::schema::Schema;
    let mut body = <ReplyBody as schemars::JsonSchema>::json_schema(g).into_object();
    for branch in body.subschemas().one_of.iter_mut().flatten() {
        if let Schema::Object(branch) = branch {
            branch.object().additional_properties = None;
        }
    }
    Schema::Object(body)
}

/// The one key beside `id` in a [`ReplyLine`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ReplyBody {
    Ok(Value),
    Err(crate::error::IpcError),
}

/// An event line: `{"event":"job_done","payload":{…}}` (§3.7). Events carry no `v` (§2.3 item 5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct EventLine {
    pub event: String,
    pub payload: Value,
}

/// The payload of `serve_ready`, always serve's first line (§2.2 item 1, §3.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ServeReady {
    pub protocol: u32,
    pub supported: Vec<u32>,
    pub pid: u32,
    pub ring: PathBuf,
    pub slots: u32,
    pub slot_bytes: u64,
    pub backend: Backend,
}

/// Where a Raw row's frames lie in the ring (§2.5 item 8, §3.7). `kind` 0 main, 1 hover,
/// 2 explain, 3 look; `backend` 0 GPU, 1 CPU (S09 §3.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FrameRef {
    pub slot: u32,
    pub gen: u64,
    pub len: u64,
    pub count: u32,
    pub request_id: u64,
    pub session: u64,
    pub w: u32,
    pub h: u32,
    pub kind: u8,
    pub backend: u8,
    pub embedded: bool,
    pub ms: f64,
}

/// What [`read_line`] read.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    /// A line is in the buffer, without its `\n`.
    Line,
    /// The line was longer than [`MAX_LINE`]; it was discarded up to and including its `\n`.
    TooLong,
    /// End of input.
    Eof,
}

/// Reads one line into `buf` (cleared first), never holding more than [`MAX_LINE`] bytes of it.
/// The rest of an over-long line is read and discarded. A last line with no `\n` still counts.
pub fn read_line(input: &mut impl BufRead, buf: &mut Vec<u8>) -> io::Result<Line> {
    buf.clear();
    let mut any = false;
    let mut too_long = false;
    loop {
        let chunk = match input.fill_buf() {
            Ok(chunk) => chunk,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if chunk.is_empty() {
            return Ok(match (any, too_long) {
                (false, _) => Line::Eof,
                (true, true) => Line::TooLong,
                (true, false) => Line::Line,
            });
        }
        any = true;
        let newline = chunk.iter().position(|&b| b == b'\n');
        let part = match newline {
            Some(i) => chunk.get(..i).unwrap_or(chunk),
            None => chunk,
        };
        if !too_long {
            if buf.len().saturating_add(part.len()) > MAX_LINE {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(part);
            }
        }
        let used = newline.map_or(chunk.len(), |i| i + 1);
        input.consume(used);
        if newline.is_some() {
            return Ok(if too_long { Line::TooLong } else { Line::Line });
        }
    }
}

/// A line the envelope rules refuse. It answers `E_IPC_ARG` with `id` (0 when no `id` could be
/// read); `cause` is the log text.
#[derive(Debug, PartialEq, Eq)]
pub struct Rejected {
    pub id: u64,
    pub cause: String,
}

/// Parses a request line under the envelope rules of §2.3 item 4: the `id` is read first from
/// the plain JSON value, then the envelope is read strictly (`deny_unknown_fields`) and its `v`
/// is checked against [`SUPPORTED_PROTOCOLS`]. The command name and the `req` type are checked
/// where the command is dispatched.
pub fn parse_request(line: &[u8]) -> Result<Request, Rejected> {
    let value: Value = serde_json::from_slice(line).map_err(|e| Rejected {
        id: 0,
        cause: format!("request line is not JSON: {e}"),
    })?;
    let id = value
        .get("id")
        .and_then(Value::as_u64)
        .filter(|&id| id >= 1)
        .ok_or_else(|| Rejected {
            id: 0,
            cause: "request line has no id of 1 or more".to_string(),
        })?;
    let req: Request = serde_json::from_value(value).map_err(|e| Rejected {
        id,
        cause: format!("request envelope: {e}"),
    })?;
    if !SUPPORTED_PROTOCOLS.contains(&req.v) {
        return Err(Rejected {
            id,
            cause: format!("protocol version {} is not supported", req.v),
        });
    }
    Ok(req)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufReader, Cursor};

    fn rejected_id(line: &str) -> u64 {
        parse_request(line.as_bytes()).unwrap_err().id
    }

    #[test]
    fn reply_line_has_id_and_exactly_one_of_ok_or_err() {
        let ok = ReplyLine {
            id: 7,
            body: ReplyBody::Ok(serde_json::json!({"a": 1})),
        };
        let text = serde_json::to_string(&ok).unwrap();
        assert_eq!(text, r#"{"id":7,"ok":{"a":1}}"#);
        assert_eq!(serde_json::from_str::<ReplyLine>(&text).unwrap(), ok);

        let err: ReplyLine =
            serde_json::from_str(r#"{"id":5,"err":{"code":"E_PREVIEW_SUPERSEDED","message":""}}"#)
                .unwrap();
        assert_eq!(err.id, 5);
        assert!(matches!(err.body, ReplyBody::Err(_)));
        let back = serde_json::to_value(&err).unwrap();
        assert_eq!(back["err"]["code"], "E_PREVIEW_SUPERSEDED");
        assert!(back.get("ok").is_none());

        // `"ok":null` is a reply (a command with no result); neither key, or both, is not.
        let unit: ReplyLine = serde_json::from_str(r#"{"id":2,"ok":null}"#).unwrap();
        assert_eq!(unit.body, ReplyBody::Ok(Value::Null));
        assert!(serde_json::from_str::<ReplyLine>(r#"{"id":1}"#).is_err());
        assert!(serde_json::from_str::<ReplyLine>(
            r#"{"id":1,"ok":1,"err":{"code":"E_INTERNAL","message":""}}"#
        )
        .is_err());
    }

    #[test]
    fn request_round_trips_and_accepts_null_req() {
        let line = r#"{"v":1,"id":7,"cmd":"library_state","req":{"hash":"ab"}}"#;
        let req = parse_request(line.as_bytes()).unwrap();
        assert_eq!(
            req,
            Request {
                v: 1,
                id: 7,
                cmd: "library_state".into(),
                req: json!({"hash": "ab"})
            }
        );
        let back: Value = serde_json::to_value(&req).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(line).unwrap());

        let none = parse_request(br#"{"v":1,"id":8,"cmd":"preview_backend","req":null}"#).unwrap();
        assert_eq!(none.req, Value::Null);
    }

    #[test]
    fn sheet_examples_round_trip() {
        // The §3.1 examples, with a concrete `Backend`.
        let frame = json!({"slot":3,"gen":12,"len":6828832,"count":1,"request_id":41,"session":2,
            "w":1600,"h":1067,"kind":0,"backend":0,"embedded":false,"ms":6.1});
        let f: FrameRef = serde_json::from_value(frame.clone()).unwrap();
        assert_eq!(
            (f.slot, f.gen, f.len, f.w, f.h),
            (3, 12, 6_828_832, 1600, 1067)
        );
        assert_eq!(serde_json::to_value(&f).unwrap(), frame);

        let ready = json!({"protocol":1,"supported":[1],"pid":4242,"ring":"/c/serve/4242-frames.bin",
            "slots":4,"slot_bytes":26230784,"backend":{"gpu":{"adapter":"Apple M1 Pro"}}});
        let r: ServeReady = serde_json::from_value(ready.clone()).unwrap();
        assert_eq!(
            r.backend,
            Backend::Gpu {
                adapter: "Apple M1 Pro".into()
            }
        );
        assert_eq!(serde_json::to_value(&r).unwrap(), ready);

        let event = json!({"event":"job_done","payload":{"kind":"scan","job":9}});
        let e: EventLine = serde_json::from_value(event.clone()).unwrap();
        assert_eq!(e.event, "job_done");
        assert_eq!(serde_json::to_value(&e).unwrap(), event);
    }

    #[test]
    fn strict_envelope_keeps_the_id() {
        // An unknown key, an unsupported `v`, a missing or mistyped field: each keeps the `id`.
        assert_eq!(
            rejected_id(r#"{"v":1,"id":7,"cmd":"library_state","req":null,"x":1}"#),
            7
        );
        assert_eq!(
            rejected_id(r#"{"v":2,"id":7,"cmd":"library_state","req":null}"#),
            7
        );
        assert_eq!(rejected_id(r#"{"v":1,"id":7,"cmd":"library_state"}"#), 7);
        assert_eq!(
            rejected_id(r#"{"v":"1","id":7,"cmd":"library_state","req":null}"#),
            7
        );
        assert_eq!(
            rejected_id(r#"{"id":7,"cmd":"library_state","req":null}"#),
            7
        );
        let v2 = parse_request(br#"{"v":2,"id":9,"cmd":"x","req":null}"#).unwrap_err();
        assert!(v2.cause.contains("version 2"), "{}", v2.cause);
    }

    #[test]
    fn unreadable_id_is_zero() {
        for line in [
            "not json",
            "",
            r#"{"id":"7"}"#,
            r#"{"v":1,"id":0,"cmd":"library_state","req":null}"#,
            r#"{"v":1,"id":-1,"cmd":"library_state","req":null}"#,
            r#"{"v":1,"id":1.5,"cmd":"library_state","req":null}"#,
            r#"{"v":1,"cmd":"library_state","req":null}"#,
            r#"[{"id":7}]"#,
            "7",
        ] {
            assert_eq!(rejected_id(line), 0, "{line}");
        }
    }

    #[test]
    fn line_cap_discards_an_over_long_line() {
        let mut data = vec![b'x'; MAX_LINE + 1];
        data.push(b'\n');
        data.extend_from_slice(b"{\"a\":1}\n");
        data.extend(std::iter::repeat_n(b'y', MAX_LINE));
        data.push(b'\n');
        data.extend_from_slice(b"last");
        // A small buffer makes every line cross many chunks.
        let mut input = BufReader::with_capacity(4093, Cursor::new(data));
        let mut buf = Vec::new();
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::TooLong);
        assert!(buf.is_empty());
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::Line);
        assert_eq!(buf, b"{\"a\":1}");
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::Line);
        assert_eq!(buf.len(), MAX_LINE);
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::Line);
        assert_eq!(buf, b"last");
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::Eof);
    }

    #[test]
    fn over_long_last_line_without_newline() {
        let mut input = Cursor::new(vec![b'z'; MAX_LINE + 10]);
        let mut buf = Vec::new();
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::TooLong);
        assert_eq!(read_line(&mut input, &mut buf).unwrap(), Line::Eof);
    }
}
