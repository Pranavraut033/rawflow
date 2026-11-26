// The only module that knows where data comes from. Screens import types and loadShoot() from here.
// Now: fixtures in app/fixtures (shapes from docs/cli.md). Later: `rawflow <command> --json` as a Tauri sidecar.

export type CliResult = { schema: 1; command: string | null; ok: boolean; error?: string; [k: string]: unknown };

const fixtures = import.meta.glob('../../fixtures/*.json', { eager: true, import: 'default' }) as Record<string, CliResult>;
const FIXTURE: Record<string, string> = {
  status: 'status', 'look auto': 'look-auto', 'presets list': 'presets-list', import: 'import',
  export: 'export', cull: 'cull', backup: 'backup', 'free-card --plan': 'free-card-plan',
};

/** Run a CLI command. ponytail: fixture lookup only; args are ignored until the sidecar lands. */
export async function run(command: string, _args: string[] = []): Promise<CliResult> {
  const doc = fixtures[`../../fixtures/${FIXTURE[command]}.json`];
  if (!doc) throw new Error(`no fixture for "${command}"`);
  if (doc.schema !== 1) throw new Error(`${command}: unsupported schema ${doc.schema}`);
  return structuredClone(doc);
}

export type ExportState = 'left' | 'changed' | 'exported';
export type CullDecision = 'kept' | 'rejected' | null;
export type BackupState = 'pending' | 'running' | 'verified';

/** One photo, merged from status + look auto + (later) cull/backup. Optional fields arrive in later phases. */
export type Photo = {
  id: string;
  state: ExportState;
  preset: string;
  strength: number;
  reason: string;                 // the "why" chip (P3)
  lookSource: 'auto' | 'manual';
  exportPath: string | null;
  scene?: string;                 // P3
  sceneP?: number;
  facts?: Record<string, unknown>;
  cull: CullDecision;
  suggest?: 'reject' | null;      // P4
  suggestWhy?: string | null;     // P4: "blurry", "eyes closed"
  sharpness?: number | null;      // P4, 0..1
  faces?: { eyes_open: boolean }[];
  backup: BackupState;
  bytes?: number;
};

export type Preset = { id: string; name: string; by: string[]; license: string };

export type Shoot = {
  name: string;
  photos: Photo[];
  presets: Preset[];
  imported: CliResult;
  exportRun: CliResult;
  backupRun: CliResult;
  freePlan: CliResult;
};

type Row = Record<string, any>;
const byId = (doc: CliResult) => new Map(((doc.photos as Row[]) ?? []).map((p) => [p.id, p]));

export async function loadShoot(): Promise<Shoot> {
  const [status, looks, cull, backup, presets, imported, exportRun, freePlan] = await Promise.all(
    ['status', 'look auto', 'cull', 'backup', 'presets list', 'import', 'export', 'free-card --plan'].map((c) => run(c)),
  );
  const L = byId(looks), C = byId(cull), B = byId(backup);
  const photos: Photo[] = (status.photos as Row[]).map((s) => {
    const l = L.get(s.id) ?? {}, c = C.get(s.id) ?? {}, b = B.get(s.id) ?? {};
    return {
      id: s.id, state: s.state, preset: s.preset, strength: l.strength ?? 1, reason: s.reason ?? l.reason ?? '',
      lookSource: s.look_source ?? 'auto', exportPath: s.export_path ?? null,
      scene: l.scene, sceneP: l.scene_p, facts: l.facts,
      cull: c.decision ?? null, suggest: c.suggest ?? null, suggestWhy: c.why ?? null,
      sharpness: c.sharpness ?? null, faces: c.faces ?? [],
      backup: b.state ?? 'pending', bytes: b.bytes,
    };
  });
  return {
    name: status.shoot as string, photos, presets: presets.presets as Preset[],
    imported, exportRun, backupRun: backup, freePlan,
  };
}

export const gb = (n: number) => `${(n / 1e9).toFixed(1)} GB`;
