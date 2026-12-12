// SPDX-License-Identifier: GPL-3.0-or-later
//! K7: a long-running preview server for a native front end, over stdin/stdout.
//!
//! In, one JSON object per line:
//!   {"open":"<path>"}                     -> {"ok":true,"session":N}
//!   {"id":N,"ev":1.2,"w":1600,"h":1067,"drag":true}   -> header line + w*h*4 RGBA bytes
//!   (`drag` is S03 drag mode, as the Tauri app sends while a slider moves; default false)
//! Out, per frame: {"id","w","h","len","engine_ms","backend"}\n then `len` raw bytes.
//! Errors: {"ok":false,"error":"..."} as a line, no bytes. Logs go to stderr.
//!
//! K7b adds:
//!   {"id":N,"w":W,"h":H,"drag":bool,"before":bool?,"hist":bool?,"set":{key:value,..}}
//!     -> {"id","w","h","len","engine_ms","backend","set_ms","hist_ms","hist","serve_ms"}\n + RGBA bytes
//!   `k7_serve lib` runs a second process with a Library and no Engine:
//!   {"lib":"<folder>","paired":false,"warm":true} -> {"ok":true,..,"items":[{..Item,"thumb":"<path>"}]}
//!     `"warm":false` replies with the items straight after scan + query (no "thumb" fields), so the
//!     client can open its first photo without waiting for N thumbnail decodes.
//!   {"thumb":<ItemKey>}               -> {"ok":true,"thumb":"<path>","thumb_ms":x}
//!
//! ponytail: one serial loop per process; the client keeps one render in flight (latest wins).

use rawflow_core::edit::{before_doc, EditDoc};
use rawflow_core::library::{ItemKey, Library, Query, ThumbKind};
use rawflow_core::preview::{DocRequest, Engine, SessionId, View, Zoom};
use rawflow_core::render::WbPreset;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

type Reply = Result<(Value, Vec<u8>), String>;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("lib") {
        let mut lib: Option<Library> = None;
        serve(|line| handle_lib(&mut lib, line));
        return;
    }
    let engine = Engine::new(true);
    eprintln!("k7_serve: backend {:?}", engine.backend());
    let mut session: Option<SessionId> = None;
    serve(|line| handle(&engine, &mut session, line));
}

fn serve(mut f: impl FnMut(&str) -> Reply) {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let reply = f(&line);
        // ponytail: one write path; a broken pipe means the app quit, so just stop.
        let ok = match reply {
            Ok((header, bytes)) => writeln!(out, "{header}")
                .and_then(|_| out.write_all(&bytes))
                .and_then(|_| out.flush()),
            Err(e) => {
                writeln!(out, "{}", json!({"ok": false, "error": e})).and_then(|_| out.flush())
            }
        };
        if ok.is_err() {
            break;
        }
    }
}

fn handle(engine: &Engine, session: &mut Option<SessionId>, line: &str) -> Reply {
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
    if let Some(set) = v["set"].as_object() {
        return render_set(engine, s, &v, set);
    }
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

/// K7b render: a fresh EditDoc from every key in `set`, then the frame, then (if asked) the histogram.
fn render_set(
    engine: &Engine,
    s: SessionId,
    v: &Value,
    set: &serde_json::Map<String, Value>,
) -> Reply {
    let num = |k: &str| v[k].as_f64().ok_or(format!("missing {k}"));
    let t0 = Instant::now();
    let t = Instant::now();
    let mut doc = EditDoc::default();
    for (k, val) in set {
        let text = match val {
            Value::String(x) => x.clone(),
            other => other.to_string(), // numbers and true/false
        };
        doc.set(k, &text).map_err(|e| format!("{k}: {e:?}"))?;
    }
    let set_ms = t.elapsed().as_secs_f64() * 1000.0;
    let before = v["before"].as_bool().unwrap_or(false);
    let req = DocRequest {
        request_id: num("id")? as u64,
        doc: doc.clone(),
        view: View {
            zoom: Zoom::Fit,
            center: (0.5, 0.5),
            viewport: (num("w")? as u32, num("h")? as u32),
        },
        before,
        clip_highlights: false,
        clip_shadows: false,
        dragging: v["drag"].as_bool().unwrap_or(false),
    };
    let f = engine.render_doc(s, &req).map_err(|e| format!("{e:?}"))?;
    // ponytail: histogram computed inline, so `hist_ms` lands on this reply (client asks on settle only).
    let (hist, hist_ms) = if v["hist"].as_bool().unwrap_or(false) {
        let t = Instant::now();
        let hdoc = if before { before_doc(&doc) } else { doc };
        let h = engine
            .histogram_doc(s, &hdoc)
            .map_err(|e| format!("{e:?}"))?;
        (json!(h), json!(t.elapsed().as_secs_f64() * 1000.0))
    } else {
        (Value::Null, Value::Null)
    };
    let header = json!({
        "id": f.request_id, "w": f.width, "h": f.height, "len": f.rgba.len(),
        "engine_ms": f.ms, "backend": format!("{:?}", f.backend),
        "set_ms": set_ms, "hist_ms": hist_ms, "hist": hist,
        "serve_ms": t0.elapsed().as_secs_f64() * 1000.0,
    });
    Ok((header, f.rgba))
}

fn handle_lib(lib: &mut Option<Library>, line: &str) -> Reply {
    let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let err = |e: rawflow_core::edit::EditError| format!("{e:?}");
    if let Some(folder) = v["lib"].as_str() {
        let dir = |k: &str| {
            std::env::var_os(k)
                .map(PathBuf::from)
                .ok_or(format!("{k} not set"))
        };
        let (data, cache) = (dir("RAWFLOW_DATA_DIR")?, dir("RAWFLOW_CACHE_DIR")?);
        let l = Library::open_in(&data.join("library"), &cache).map_err(err)?;
        let paired = v["paired"].as_bool().unwrap_or(false);
        let t = Instant::now();
        let id = l.add_folder(Path::new(folder)).map_err(err)?;
        // ponytail: no hashing; items stay Pending keys, so no persisted edits or edited thumbnails.
        let rep = l
            .scan(id, paired, &|_| {}, &AtomicBool::new(false))
            .map_err(err)?;
        let scan_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let items = l
            .query(&Query {
                show_paired_jpegs: paired,
                ..Query::default()
            })
            .map_err(err)?;
        let query_ms = t.elapsed().as_secs_f64() * 1000.0;
        if !v["warm"].as_bool().unwrap_or(true) {
            let reply = json!({
                "ok": true, "folder_id": id, "listed": rep.listed, "pending": rep.pending,
                "scan_ms": scan_ms, "query_ms": query_ms, "items": items,
            });
            *lib = Some(l);
            return Ok((reply, Vec::new()));
        }
        // ponytail: pre-warm every base thumbnail synchronously in this one reply
        // (ceiling: N x embedded-preview decode on a cold cache; fine for a few hundred files).
        let t = Instant::now();
        let thumbs = || std::fs::read_dir(cache.join("thumbs")).map_or(0, |d| d.count());
        let before = thumbs();
        let out: Vec<Value> = items
            .iter()
            .map(|it| {
                let mut o = json!(it);
                match l.thumbnail(&it.key, ThumbKind::Base) {
                    Ok(p) => o["thumb"] = json!(p),
                    Err(e) => {
                        o["thumb"] = Value::Null;
                        o["thumb_error"] = json!(format!("{e:?}"));
                    }
                }
                o
            })
            .collect();
        let warmed_new = thumbs().saturating_sub(before);
        let warm_ms = t.elapsed().as_secs_f64() * 1000.0;
        let reply = json!({
            "ok": true, "folder_id": id, "listed": rep.listed, "pending": rep.pending,
            "scan_ms": scan_ms, "query_ms": query_ms, "warm_ms": warm_ms, "warmed_new": warmed_new,
            "items": out,
        });
        *lib = Some(l);
        return Ok((reply, Vec::new()));
    }
    if !v["thumb"].is_null() {
        let l = lib.as_ref().ok_or("send lib first")?;
        let key: ItemKey = serde_json::from_value(v["thumb"].clone()).map_err(|e| e.to_string())?;
        let t = Instant::now();
        let p = l.thumbnail(&key, ThumbKind::Base).map_err(err)?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        return Ok((json!({"ok": true, "thumb": p, "thumb_ms": ms}), Vec::new()));
    }
    Err("unknown command".into())
}
