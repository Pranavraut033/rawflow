// SPDX-License-Identifier: GPL-3.0-or-later
//! `IpcError` (S09 §3.3), the error-code registry (§3.4) and the panic boundary (§2 item 4).

use rawflow_core::edit::EditError;
use rawflow_core::export::ExportError;
use rawflow_core::models::ModelError;
use rawflow_core::preset::PresetError;
use rawflow_core::preview::PreviewError;
use rawflow_core::render::RenderError;
use rawflow_core::trips::TripError;
use rawflow_core::workflow::AutoError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};

macro_rules! error_codes {
    ($($c:ident),* $(,)?) => {
        /// Every code of S09 §3.4, all sheets, plus the shell's own. The variant name is the wire string.
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS))]
        #[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
        pub enum ErrorCode { $($c),* }

        impl ErrorCode {
            pub const ALL: &'static [ErrorCode] = &[$(ErrorCode::$c),*];

            pub fn as_str(self) -> &'static str {
                match self { $(ErrorCode::$c => stringify!($c)),* }
            }

            pub fn from_code(s: &str) -> Option<ErrorCode> {
                Self::ALL.iter().copied().find(|c| c.as_str() == s)
            }
        }
    };
}

error_codes! {
    // S01 (EditError)
    E_LIBRARY_NEWER, E_LIBRARY_IO, E_LIBRARY_BUSY, E_DOC_NEWER, E_DOC_PARSE, E_PRESET_MISSING,
    E_DOC_INVALID, E_DOC_RANGE, E_ARG, E_HISTORY_UNKNOWN, E_PHOTO_UNKNOWN, E_MIGRATE_ROW,
    // S02 (RenderError)
    E_DECODE_UNSUPPORTED, E_DECODE_CORRUPT, E_LUT_MISSING, E_RENDER_IO, E_RENDER_ENCODE, E_PICK_UNUSABLE,
    // S03 (PreviewError)
    E_PREVIEW_GPU_LOST, E_PREVIEW_MEMORY, E_PREVIEW_SESSION, E_PREVIEW_SUPERSEDED,
    // S04 (EditError)
    E_FOLDER_MISSING, E_FOLDER_DENIED, E_FOLDER_NESTED, E_FILE_UNREADABLE, E_FORMAT_UNSUPPORTED,
    // S05
    E_BATCH_STALE, E_VERSION_LIMIT, E_VERSION_LAST, E_MASK_LIMIT,
    // S04 item 37
    E_LIBRARY_COPY,
    // S06 (PresetError)
    E_PRESET_INVALID, E_PRESET_NEWER, E_SHARE_CORRUPT, E_SHARE_NEWER, E_SHARE_TOO_LARGE, E_SHARE_ARCHIVE,
    E_QR_NOT_FOUND, E_SHARE_QR_TOO_LONG, E_SHARE_LUT, E_PRESET_RESERVED_ID, E_PRESET_BUILTIN,
    E_PRESET_UNKNOWN, E_PRESET_IO,
    // S07 (SyncError)
    E_SYNC_OFFLINE, E_SYNC_BUSY, E_SYNC_AUTH, E_SYNC_QUOTA, E_SYNC_RCLONE, E_SYNC_NEWER,
    E_SYNC_SIDECAR_INVALID, E_SYNC_VERIFY, E_SYNC_ORIGINAL_MISMATCH, E_SYNC_DOWNLOAD, E_SYNC_PLAN,
    E_SYNC_LAST_COPY,
    // S08 (ExportError)
    E_EXPORT_SETTING, E_EXPORT_NAME, E_EXPORT_DEST, E_EXPORT_DISK_FULL, E_EXPORT_BUSY,
    E_EXPORT_WOULD_OVERWRITE, E_EXPORT_OFFLINE, E_EXPORT_PLAN,
    // S12 (UpscaleError)
    E_UPSCALE_NO_MODEL, E_UPSCALE_DOWNLOAD, E_UPSCALE_HASH, E_UPSCALE_MEMORY, E_UPSCALE_TOO_LARGE,
    // S13 (TripError)
    E_TRIP_EXISTS, E_TRIP_COLLISION, E_TRIP_UNKNOWN,
    // S09 item 11 (ModelError)
    E_MODEL_MISSING, E_MODEL_OFFLINE, E_MODEL_DOWNLOAD, E_MODEL_HASH, E_MODEL_DISK,
    // S09 (shell)
    E_IPC_ARG, E_INTERNAL, E_JOB_BUSY, E_V1,
}

const SOMETHING_WRONG: &str = "Something went wrong. Please try again.";

/// Codes the UI never shows (§3.4): `message` is "".
fn silent(c: ErrorCode) -> bool {
    matches!(
        c,
        ErrorCode::E_PREVIEW_SESSION | ErrorCode::E_PREVIEW_SUPERSEDED | ErrorCode::E_SYNC_BUSY
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IpcError {
    pub code: ErrorCode,
    pub message: String,
    pub detail: Option<Value>,
}

impl IpcError {
    /// A core error: its stable `code()`, its `Display` sentence, its named data.
    fn core(code: &str, message: String, detail: Value) -> Self {
        let Some(code) = ErrorCode::from_code(code) else {
            // A core code this shell does not list: a bug, shown as the generic error.
            crate::log::bug("E_INTERNAL", &format!("unregistered error code {code}"));
            return Self::internal();
        };
        Self {
            code,
            message: if silent(code) { String::new() } else { message },
            detail: Some(detail),
        }
    }

    pub fn internal() -> Self {
        Self {
            code: ErrorCode::E_INTERNAL,
            message: SOMETHING_WRONG.to_string(),
            detail: None,
        }
    }

    /// The non-document parts of a request did not deserialise (logged as a bug; the core is not called).
    pub fn ipc_arg(cause: impl std::fmt::Display) -> Self {
        crate::log::bug(
            "E_IPC_ARG",
            &format!("bug: a request did not deserialise: {cause}"),
        );
        Self {
            code: ErrorCode::E_IPC_ARG,
            message: SOMETHING_WRONG.to_string(),
            detail: None,
        }
    }

    /// A v1 card function failed (S09 §3.3): `message` is v1's own text. v1 errors carry no code, so no `detail`.
    pub fn v1(e: impl std::fmt::Display) -> Self {
        Self {
            code: ErrorCode::E_V1,
            message: e.to_string(),
            detail: None,
        }
    }

    /// `job_busy` for a job that waits for all others, and for those that wait for it.
    pub fn busy_elsewhere() -> Self {
        Self {
            message: "rawflow is still busy with something else. Try again when it is done."
                .to_string(),
            ..Self::job_busy()
        }
    }

    pub fn job_busy() -> Self {
        Self {
            code: ErrorCode::E_JOB_BUSY,
            message: "This is already running.".to_string(),
            detail: None,
        }
    }
}

impl From<EditError> for IpcError {
    fn from(e: EditError) -> Self {
        Self::core(e.code(), e.to_string(), e.detail())
    }
}

impl From<PresetError> for IpcError {
    fn from(e: PresetError) -> Self {
        Self::core(e.code(), e.to_string(), e.detail())
    }
}

impl From<AutoError> for IpcError {
    fn from(e: AutoError) -> Self {
        match e {
            AutoError::Edit(e) => e.into(),
            AutoError::Render(e) => e.into(),
        }
    }
}

fn render_detail(e: &RenderError) -> Value {
    match e {
        RenderError::LutMissing(r) => json!({ "ref": r }),
        RenderError::Io(cause) => json!({ "cause": cause }),
        _ => json!({}),
    }
}

impl From<RenderError> for IpcError {
    fn from(e: RenderError) -> Self {
        Self::core(e.code(), e.to_string(), render_detail(&e))
    }
}

impl From<PreviewError> for IpcError {
    fn from(e: PreviewError) -> Self {
        let detail = match &e {
            PreviewError::Render(r) => render_detail(r),
            PreviewError::Edit(x) => x.detail(),
            PreviewError::Memory { context } => json!({ "context": context }),
            PreviewError::Session | PreviewError::Superseded => json!({}),
        };
        Self::core(e.code(), e.to_string(), detail)
    }
}

impl From<ExportError> for IpcError {
    fn from(e: ExportError) -> Self {
        let detail = match &e {
            ExportError::Dest { dest } => json!({ "dest": dest }),
            ExportError::WouldOverwrite { path } => json!({ "path": path }),
            ExportError::Name { why } => json!({ "why": why }),
            ExportError::Setting { name, why } => json!({ "name": name, "why": why }),
            ExportError::Library(x) => x.detail(),
            _ => json!({}),
        };
        Self::core(e.code(), e.to_string(), detail)
    }
}

impl From<ModelError> for IpcError {
    fn from(e: ModelError) -> Self {
        Self::core(e.code(), e.to_string(), json!({}))
    }
}

/// S13 §4. A file-system or v1 failure is `E_V1` with its text, as the other card commands; a bad
/// name or selection is `E_IPC_ARG` carrying the core's sentence (the UI checks names before it sends).
impl From<TripError> for IpcError {
    fn from(e: TripError) -> Self {
        match e {
            TripError::Library(e) => e.into(),
            TripError::Io { cause } => Self::v1(cause),
            e => Self::core(e.code(), e.to_string(), e.detail()),
        }
    }
}

thread_local! {
    /// How many `guard`s this thread is inside (they nest: serve's request thread wraps `dispatch`).
    static GUARDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// True while this thread runs inside `guard`, which logs its own panics: a panic hook skips them
/// (S14 §2.8 item 1).
pub fn in_guard() -> bool {
    GUARDS.with(std::cell::Cell::get) > 0
}

/// The panic boundary of every command and job body: a panic is `E_INTERNAL`, the app stays open.
/// (The `Library` mutex is poison-tolerant in the core, and its transactions roll back on drop.)
pub fn guard<T>(f: impl FnOnce() -> Result<T, IpcError>) -> Result<T, IpcError> {
    GUARDS.with(|g| g.set(g.get() + 1));
    let caught = catch_unwind(AssertUnwindSafe(f));
    GUARDS.with(|g| g.set(g.get().saturating_sub(1)));
    match caught {
        Ok(r) => r,
        Err(p) => {
            let what = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            crate::log::panic_line(&what);
            Err(IpcError::internal())
        }
    }
}
