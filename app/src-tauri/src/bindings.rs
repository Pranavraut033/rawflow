// SPDX-License-Identifier: GPL-3.0-or-later
//! TypeScript generation (S09 §3.9): types by `ts-rs`, wrappers and runtime lists from the command table.
//! `export_all(dir)` writes everything into `app/src/bindings/`; the `export_bindings` test calls it.

use crate::commands::*;
use crate::error::{ErrorCode, IpcError};
use crate::jobs::*;
use crate::registry::{commands, Kind};
use rawflow_core::auto::{AutoFix, AutoReplaces};
use rawflow_core::backup::{BackupPhoto, BackupRun, RestorePlan};
use rawflow_core::cloud::CloudPlaces;
use rawflow_core::details::{Detail, Details};
use rawflow_core::edit::{
    ChoiceOption, ControlKind, CropHandle, CropNudge, CropRatio, CropSwap, CurveChannel, CurveEdit,
    CurveOp, EditDoc, ExplainPlan, FineTune, HslTab, LocalEdit, LocalOp, LocalRoom, Panel,
    PanelControl, PanelSection, PreferPair,
};
use rawflow_core::export::{ExportPlan, ExportPresets, ExportReport, ExportSample};
use rawflow_core::level::Levelled;
use rawflow_core::library::*;
use rawflow_core::migrate::MigrationReport;
use rawflow_core::models::ModelInfo;
use rawflow_core::notes::{Note, Severity};
use rawflow_core::preset::InstallOutcome;
use rawflow_core::presets::{PresetEntry, PresetShelves};
use rawflow_core::preview::{
    Backend, CropFrame, Histogram, LocalKind, LocalMark, LocalMarks, LocalPoint, LocalPoints,
    RetouchMark, RetouchMarks, RetouchPoint, RetouchSource, SessionId,
};
use rawflow_core::share::Credit;
use rawflow_core::trips::{
    CardPhoto, MergePlan, MergeReport, PlannedTrip, Problem, RowTag, Trip, TripPlan, TripRow,
    TripSel, TripStatus,
};
use rawflow_core::workflow::AutoDoc;
use std::fmt::Write as _;
use std::path::Path;
use ts_rs::TS;

const SPDX: &str = "// SPDX-License-Identifier: GPL-3.0-or-later\n";

/// TypeScript spelling of `T`, as it appears in a signature.
pub use api::registry::ts_name;

fn export<T: TS + 'static>(dir: &Path) -> Result<(), String> {
    T::export_all(&ts_rs::Config::default().with_out_dir(dir)).map_err(|e| e.to_string())
}

fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in snake.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn pascal(snake: &str) -> String {
    let c = camel(snake);
    let mut cs = c.chars();
    cs.next()
        .map(|f| f.to_uppercase().collect::<String>() + cs.as_str())
        .unwrap_or_default()
}

/// Every type the UI sees: requests, responses, `IpcError`, `ErrorCode`, `JobKind`, `JobResult`, event payloads.
fn export_types(dir: &Path) -> Result<(), String> {
    export::<AddFolderReq>(dir)?;
    export::<ScanReq>(dir)?;
    export::<HashPendingReq>(dir)?;
    export::<EnsureHashedReq>(dir)?;
    export::<ThumbnailReq>(dir)?;
    export::<HashReq>(dir)?;
    export::<CommitReq>(dir)?;
    export::<InfoSetReq>(dir)?;
    export::<PhotoInfo>(dir)?;
    export::<PhotoVersions>(dir)?;
    export::<VersionAddReq>(dir)?;
    export::<VersionRenameReq>(dir)?;
    export::<VersionReq>(dir)?;
    export::<SetRatingReq>(dir)?;
    export::<SetFlagReq>(dir)?;
    export::<SetFlagsReq>(dir)?;
    export::<ExportPlanReq>(dir)?;
    export::<ExportRunReq>(dir)?;
    export::<ExportSampleReq>(dir)?;
    export::<ExportSample>(dir)?;
    export::<ExportPresetReq>(dir)?;
    export::<ExportPresetSaveReq>(dir)?;
    export::<ExportPresets>(dir)?;
    export::<CardPhoto>(dir)?;
    export::<BackupPhotosReq>(dir)?;
    export::<BackupPhoto>(dir)?;
    export::<PreviewOpenReq>(dir)?;
    export::<PreviewCloseReq>(dir)?;
    export::<PreviewRenderReq>(dir)?;
    export::<PreviewHoverReq>(dir)?;
    export::<PreviewLookThumbsReq>(dir)?;
    export::<PreviewHistogramReq>(dir)?;
    export::<JobCancelReq>(dir)?;
    export::<MetadataReq>(dir)?;
    export::<Meta>(dir)?;
    export::<DetailsReq>(dir)?;
    export::<Details>(dir)?;
    export::<Detail>(dir)?;
    export::<RestoreReq>(dir)?;
    export::<HistoryNameReq>(dir)?;
    export::<SnapshotReq>(dir)?;
    export::<UndoBatchReq>(dir)?;
    export::<MigrateReq>(dir)?;
    export::<PasteBatchReq>(dir)?;
    export::<ApplyPresetBatchReq>(dir)?;
    export::<AutoBatchReq>(dir)?;
    export::<ResetGroupReq>(dir)?;
    export::<BeforeDocReq>(dir)?;
    export::<OriginLabelReq>(dir)?;
    export::<PreviewExplainReq>(dir)?;
    export::<PickWhiteReq>(dir)?;
    export::<RetouchPointReq>(dir)?;
    export::<RetouchSourceReq>(dir)?;
    export::<RetouchMarksReq>(dir)?;
    export::<LocalNewReq>(dir)?;
    export::<LocalPointsReq>(dir)?;
    export::<ReasonPartsReq>(dir)?;
    export::<SettingsSetReq>(dir)?;
    export::<LocalGetReq>(dir)?;
    export::<LocalSetReq>(dir)?;
    export::<AppPaths>(dir)?;
    export::<CardImportReq>(dir)?;
    export::<CardCullReq>(dir)?;
    export::<CardBackupReq>(dir)?;
    export::<CardFreePlanReq>(dir)?;
    export::<CardFreeApplyReq>(dir)?;
    export::<BackupPlan>(dir)?;
    export::<CardFreePlan>(dir)?;
    export::<CardTripsPlanReq>(dir)?;
    export::<CardTripsRowsReq>(dir)?;
    export::<CardTripsMergeReq>(dir)?;
    export::<CardTripsRows>(dir)?;
    export::<TripRow>(dir)?;
    export::<RowTag>(dir)?;
    export::<Problem>(dir)?;
    export::<CardImportTripsReq>(dir)?;
    export::<TripStatusReq>(dir)?;
    export::<TripStatus>(dir)?;
    export::<BackupRun>(dir)?;
    export::<BackupCheckReq>(dir)?;
    export::<BackupRestorePlanReq>(dir)?;
    export::<BackupRestoreApplyReq>(dir)?;
    export::<RestorePlan>(dir)?;
    export::<CloudPlaces>(dir)?;
    export::<CloudConnectReq>(dir)?;
    export::<CloudAlbumReq>(dir)?;
    export::<LibraryCopyReq>(dir)?;
    export::<CopyPlan>(dir)?;
    export::<ModelReq>(dir)?;
    export::<ModelInfo>(dir)?;
    export::<TripRenameReq>(dir)?;
    export::<TripMergeReq>(dir)?;
    export::<GridQueryReq>(dir)?;
    export::<ShelfQueryReq>(dir)?;
    export::<ApplyPresetReq>(dir)?;
    export::<PresetShelves>(dir)?;
    export::<PhotoNotesReq>(dir)?;
    export::<PhotoCheckReq>(dir)?;
    export::<LibraryNotesSummaryReq>(dir)?;
    export::<PhotoNotes>(dir)?;
    export::<Note>(dir)?;
    export::<Severity>(dir)?;
    export::<GridOptions>(dir)?;
    export::<Smart>(dir)?;
    export::<TripsImportResult>(dir)?;
    export::<TripPlan>(dir)?;
    export::<PlannedTrip>(dir)?;
    export::<TripSel>(dir)?;
    export::<Trip>(dir)?;
    export::<MergePlan>(dir)?;
    export::<MergeReport>(dir)?;
    export::<HistoryEntry>(dir)?;
    export::<HistoryRow>(dir)?;
    // pulls in `EditDoc`, so it stays below `Details` and `PickWhiteReq`: of two types with one name the first wins
    export::<VersionsReply>(dir)?;
    export::<BatchReport>(dir)?;
    export::<EditAutoReq>(dir)?;
    export::<EditAutoTakeBackReq>(dir)?;
    export::<EditAutoReplacesReq>(dir)?;
    export::<EditAutoBatchReq>(dir)?;
    export::<EditQuickBatchReq>(dir)?;
    export::<EditPreferPairReq>(dir)?;
    export::<AutoFix>(dir)?;
    export::<AutoReplaces>(dir)?;
    export::<PreferPair>(dir)?;
    export::<LevelLinesReq>(dir)?;
    export::<Levelled>(dir)?;
    export::<MigrationReport>(dir)?;
    export::<AutoDoc>(dir)?;
    export::<EditDoc>(dir)?;
    export::<Panel>(dir)?;
    export::<PanelState>(dir)?;
    export::<SectionLayout>(dir)?;
    export::<PanelChange>(dir)?;
    export::<PanelChangeReq>(dir)?;
    export::<PanelUsedReq>(dir)?;
    export::<PanelSection>(dir)?;
    export::<PanelControl>(dir)?;
    export::<ControlKind>(dir)?;
    export::<ChoiceOption>(dir)?;
    export::<RotateReq>(dir)?;
    export::<FlipReq>(dir)?;
    export::<CropNudgeReq>(dir)?;
    export::<CropSnapReq>(dir)?;
    export::<CropNudge>(dir)?;
    export::<CropFitReq>(dir)?;
    export::<CropSwapReq>(dir)?;
    export::<CropSwap>(dir)?;
    export::<CropRatio>(dir)?;
    export::<CropFrame>(dir)?;
    export::<RetouchPoint>(dir)?;
    export::<RetouchSource>(dir)?;
    export::<RetouchMarks>(dir)?;
    export::<RetouchMark>(dir)?;
    export::<LocalKind>(dir)?;
    export::<LocalPoint>(dir)?;
    export::<LocalPoints>(dir)?;
    export::<LocalMark>(dir)?;
    export::<LocalMarks>(dir)?;
    export::<LocalReq>(dir)?;
    export::<LocalOp>(dir)?;
    export::<LocalRoom>(dir)?;
    export::<LocalEdit>(dir)?;
    export::<CurveReq>(dir)?;
    export::<CropHandle>(dir)?;
    export::<CurveChannel>(dir)?;
    export::<CurveOp>(dir)?;
    export::<CurveEdit>(dir)?;
    export::<ExplainPlanReq>(dir)?;
    export::<ExplainPlan>(dir)?;
    export::<FineTuneReq>(dir)?;
    export::<FineTune>(dir)?;
    export::<HslTab>(dir)?;
    export::<PreviewExplainPairReq>(dir)?;
    export::<PresetEntry>(dir)?;
    export::<PresetFromEditReq>(dir)?;
    export::<PresetInstallReq>(dir)?;
    export::<PresetUpdateReq>(dir)?;
    export::<PresetIdReq>(dir)?;
    export::<PresetJsonReq>(dir)?;
    export::<SharePathReq>(dir)?;
    export::<ShareExportReq>(dir)?;
    export::<ShareCodeReq>(dir)?;
    export::<QrPngReq>(dir)?;
    export::<OpenExternalReq>(dir)?;
    export::<ImportedReply>(dir)?;
    export::<InstallOutcome>(dir)?;
    export::<Credit>(dir)?;
    export::<SettingsChanged>(dir)?;
    export::<MenuAction>(dir)?;
    export::<Setting>(dir)?;
    export::<Query>(dir)?;
    export::<Folder>(dir)?;
    export::<Item>(dir)?;
    export::<PhotoState>(dir)?;
    export::<Counts>(dir)?;
    export::<ExportState>(dir)?;
    export::<ExportPlan>(dir)?;
    export::<ExportReport>(dir)?;
    export::<ScanReport>(dir)?;
    export::<HashReport>(dir)?;
    export::<Backend>(dir)?;
    export::<Histogram>(dir)?;
    export::<SessionId>(dir)?;
    export::<IpcError>(dir)?;
    export::<ErrorCode>(dir)?;
    export::<JobId>(dir)?;
    export::<JobKind>(dir)?;
    export::<JobResult>(dir)?;
    export::<JobProgress>(dir)?;
    export::<JobDone>(dir)?;
    export::<JobFailed>(dir)?;
    export::<LibraryChanged>(dir)?;
    export::<PhotoHashed>(dir)?;
    export::<PreviewNotice>(dir)?;
    Ok(())
}

/// ts-rs writes 64-bit integers as `bigint`; they travel as JSON numbers, so they are `number` here.
/// Every file also gets its SPDX line.
fn fix_files(dir: &Path, top: bool, stems: &mut Vec<String>) -> Result<(), String> {
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.is_dir() {
            fix_files(&p, false, stems)?; // ts-rs puts `serde_json/JsonValue.ts` in a subfolder
        } else if p.extension().is_some_and(|x| x == "ts") {
            let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
            let mut text = text.replace("bigint", "number");
            if !text.starts_with(SPDX) {
                text.insert_str(0, SPDX);
            }
            std::fs::write(&p, text).map_err(|e| e.to_string())?;
            if let (true, Some(s)) = (top, p.file_stem().and_then(|s| s.to_str())) {
                stems.push(s.to_string());
            }
        }
    }
    Ok(())
}

fn runtime_ts() -> String {
    let list = |items: Vec<String>| {
        items
            .iter()
            .map(|s| format!("  \"{s}\",\n"))
            .collect::<String>()
    };
    let mut s = String::from(SPDX);
    s.push_str("// Generated by `npm run bindings` (cargo test -p rawflow-app export_bindings). Do not edit.\n");
    s.push_str("// Runtime lists that match the generated unions and the command table.\n\n");
    let _ = write!(
        s,
        "export const ERROR_CODES = [\n{}] as const;\n\n",
        list(
            ErrorCode::ALL
                .iter()
                .map(|c| c.as_str().to_string())
                .collect()
        )
    );
    let _ = write!(
        s,
        "export const JOB_KINDS = [\n{}] as const;\n\n",
        list(
            JobKind::ALL
                .iter()
                .map(|k| k.as_str().to_string())
                .collect()
        )
    );
    let _ = write!(
        s,
        "export const COMMAND_NAMES = [\n{}] as const;\n\n",
        list(commands().iter().map(|c| c.name.to_string()).collect())
    );
    let _ = write!(
        s,
        "export const EVENT_NAMES = [\n{}] as const;\n",
        list(EVENTS.iter().map(|(n, _)| (*n).to_string()).collect())
    );
    s
}

/// Identifiers in a TypeScript type that name a generated file, for the import line.
fn used_types(ts: &str, stems: &[String]) -> Vec<String> {
    ts.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| stems.iter().any(|s| s == w))
        .map(str::to_string)
        .collect()
}

fn commands_ts(stems: &[String]) -> String {
    let cmds = commands();
    let mut used: Vec<String> = vec![];
    for c in &cmds {
        used.extend(used_types(&c.res, stems));
        used.extend(c.req.iter().flat_map(|r| used_types(r, stems)));
    }
    for (_, ty) in EVENTS {
        used.extend(used_types(ty, stems));
    }
    used.sort();
    used.dedup();
    // `serde_json::Value` is `JsonValue`, generated into a subfolder, so it is not one of `stems`.
    let json = cmds.iter().any(|c| {
        let json = ["JsonValue".to_string()];
        !used_types(&c.res, &json).is_empty()
            || c.req.iter().any(|r| !used_types(r, &json).is_empty())
    });

    let mut s = String::from(SPDX);
    s.push_str("// Generated by `npm run bindings` (cargo test -p rawflow-app export_bindings). Do not edit.\n");
    s.push_str("// The only file that calls Tauri's `invoke` or `listen` (S09-A3).\n\n");
    s.push_str("import { invoke } from \"@tauri-apps/api/core\";\n");
    s.push_str("import { listen, type UnlistenFn } from \"@tauri-apps/api/event\";\n");
    for u in &used {
        let _ = writeln!(s, "import type {{ {u} }} from \"./{u}\";");
    }
    if json {
        s.push_str("import type { JsonValue } from \"./serde_json/JsonValue\";\n");
    }
    s.push('\n');

    for c in &cmds {
        let f = camel(c.name);
        let (param, arg) = match &c.req {
            Some(r) => (format!("req: {r}"), "{ req }"),
            None => (String::new(), "{ req: null }"),
        };
        let kind = match c.kind {
            Kind::Quick => "quick",
            Kind::Job => "job, answers a JobId; progress and result arrive as events",
            Kind::Raw => "raw bytes, S09 §3.6",
        };
        let _ = writeln!(s, "/** `{}` ({kind}) */", c.name);
        let _ = writeln!(
            s,
            "export function {f}({param}): Promise<{}> {{\n  return invoke<{}>(\"{}\", {arg});\n}}\n",
            c.res, c.res, c.name
        );
    }

    s.push_str("/** All commands as one object, so tests can swap it (`src/ipc/mock.ts`). */\n");
    s.push_str("export interface Commands {\n");
    for c in &cmds {
        let param = c
            .req
            .as_ref()
            .map(|r| format!("req: {r}"))
            .unwrap_or_default();
        let _ = writeln!(s, "  {}({param}): Promise<{}>;", camel(c.name), c.res);
    }
    s.push_str("}\n\nexport const commands: Commands = {\n");
    for c in &cmds {
        let _ = writeln!(s, "  {},", camel(c.name));
    }
    s.push_str("};\n\n");

    s.push_str("/** Event payloads by event name (S09 §3.5). */\nexport interface EventMap {\n");
    for (name, ty) in EVENTS {
        let _ = writeln!(s, "  {name}: {ty};");
    }
    s.push_str("}\n\n");
    for (name, ty) in EVENTS {
        let _ = writeln!(
            s,
            "export function on{}(handler: (payload: {ty}) => void): Promise<UnlistenFn> {{\n  return listen<{ty}>(\"{name}\", (e) => handler(e.payload));\n}}\n",
            pascal(name)
        );
    }
    s
}

/// Writes every type, `runtime.ts` and `commands.ts` into `dir`.
pub fn export_all(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    export_types(dir)?;
    std::fs::write(dir.join("runtime.ts"), runtime_ts()).map_err(|e| e.to_string())?;
    let mut stems = vec![];
    fix_files(dir, true, &mut stems)?;
    // `FolderId` is an i64 alias: ts-rs names it `bigint`; on the wire it is a JSON number.
    let commands = commands_ts(&stems).replace("bigint", "number");
    std::fs::write(dir.join("commands.ts"), commands).map_err(|e| e.to_string())?;
    Ok(())
}

/// `app/src/bindings/`, from this crate's manifest.
pub fn default_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/bindings")
}
