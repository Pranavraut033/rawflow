// SPDX-License-Identifier: GPL-3.0-or-later
//! K7: a long-running preview server for a native front end, over stdin/stdout.
//!
//! In, one JSON object per line:
//!   {"open":"<path>"}                     -> {"ok":true,"session":N}
//!   {"id":N,"ev":1.2,"w":1600,"h":1067,"drag":true}   -> header line + w*h*4 RGBA bytes
//!   (`drag` is S03 drag mode, as the Tauri app sends while a slider moves; default false)
//! Out, per frame: {"id","w","h","len","engine_ms","backend"}\n then `len` raw bytes.
//! Errors: {"ok":false,"error":"..."} as a line, no bytes. Logs go to stderr.

use rawflow_core::edit::EditDoc;
use rawflow_core::preview::{DocRequest, Engine, SessionId, View, Zoom};
use rawflow_core::render::WbPreset;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::Path;

fn main() {
    let engine = Engine::new(true);
    eprintln!("k7_serve: backend {:?}", engine.backend());
    let mut session: Option<SessionId> = None;
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let reply = handle(&engine, &mut session, &line);
        // ponytail: one write path; a broken pipe means the app quit, so just stop.
        let ok = match reply {
            Ok((header, bytes)) => writeln!(out, "{header}")
                .and_then(|_| out.write_all(&bytes))
                .and_then(|_| out.flush()),
            Err(e) => writeln!(out, "{}", json!({"ok": false, "error": e})).and_then(|_| out.flush()),
        };
        if ok.is_err() {
            break;
        }
    }
}

fn handle(
    engine: &Engine,
    session: &mut Option<SessionId>,
    line: &str,
) -> Result<(Value, Vec<u8>), String> {
    let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    if let Some(path) = v["open"].as_str() {
        if let Some(old) = session.take() {
            engine.close(old);
        }
        let s = engine
            .open(Path::new(path), WbPreset::AsShot)
            .map_err(|e| format!("{e:?}"))?;
        *session = Some(s);
        return Ok((json!({"ok": true, "session": s.0}), Vec::new()));
    }
    let s = session.ok_or("no photo open")?;
    let num = |k: &str| v[k].as_f64().ok_or(format!("missing {k}"));
    let mut doc = EditDoc::default();
    doc.set("exposure_ev", &num("ev")?.to_string())
        .map_err(|e| format!("{e:?}"))?;
    let req = DocRequest {
        request_id: num("id")? as u64,
        doc,
        view: View {
            zoom: Zoom::Fit,
            center: (0.5, 0.5),
            viewport: (num("w")? as u32, num("h")? as u32),
        },
        before: false,
        clip_highlights: false,
        clip_shadows: false,
        dragging: v["drag"].as_bool().unwrap_or(false),
    };
    let f = engine.render_doc(s, &req).map_err(|e| format!("{e:?}"))?;
    let header = json!({
        "id": f.request_id, "w": f.width, "h": f.height, "len": f.rgba.len(),
        "engine_ms": f.ms, "backend": format!("{:?}", f.backend),
    });
    Ok((header, f.rgba))
}
