// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view's right panel (S10 §2.2, §2.4; S12 §2.1): controls by group, an adaptive front list, "More",
// the Panel menu, notices with Undo, learning-mode help, "?" and tips.
import { useCallback, useEffect, useMemo, useState } from "react";
import { btn } from "../../../components/ui";
import { CONTROLS, GROUP_IDS, type GroupId } from "../../../controls";
import { useApi } from "../../../ipc/client";
import { useApp } from "../../../state/app";
import { itemId } from "../../../state/doc";
import { useHelp } from "../../../state/help";
import { text } from "../../../text";
import { useEdit } from "../context";
import { useDeps } from "./common";
import { readNumber } from "./fields";
import { frontIds, moreIds, parseLayout, pin, unpin, type PanelLayout } from "./layout";
import { Row } from "./Row";
import { bulkChange, handChange, run, startRun, takeNotice, undoNotice, type PanelNotice } from "./run";
import { histogramTips, isoTrigger, TIP_CONTROL, TIP_VISIBLE_MS, TIPS_PER_RUN, type TipId } from "./tips";

export { resetPanelRun } from "./run";

const GROUP_LABEL: Record<GroupId, string> = {
  light: "Light",
  colour: "Colour",
  detail: "Detail",
  effects: "Effects",
  geometry: "Geometry",
  optics: "Optics",
};

const byId = (id: string) => CONTROLS.find((c) => c.id === id);

export function Panel() {
  const app = useApp();
  const { commands } = useApi();
  const edit = useEdit();
  const help = useHelp();
  const deps = useDeps();
  const learning = app.settings.learning_mode !== false;
  const [layout, setLayout] = useState<PanelLayout | null>(run.layout);
  const [more, setMore] = useState(run.more);
  const [notice, setNotice] = useState<PanelNotice | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  // One object per showing, so a tip that comes back for the next photo restarts its 1 s count.
  const [tip, setTip] = useState<{ id: TipId } | null>(null);
  const startCopy = app.settings.panel_layout;

  // The start of the run happens once; every later mount shows what the run has made of it.
  useEffect(() => {
    let dead = false;
    void startRun(deps, parseLayout(startCopy)).then(() => {
      if (dead) return;
      setLayout(run.layout);
      const n = takeNotice();
      if (n) setNotice(n);
    });
    return () => {
      dead = true;
    };
    // `startCopy` is read once: the layout is never refreshed mid-run (S10-A31).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const openMore = useCallback((g: GroupId, open: boolean) => {
    run.more = { ...run.more, [g]: open };
    setMore(run.more);
  }, []);

  const change = (f: (l: PanelLayout) => PanelLayout) => setLayout(handChange(deps, f));

  const bulk = async (kind: "show" | "reset") => {
    setMenuOpen(false);
    const r = await bulkChange(deps, kind);
    setLayout(r.layout);
    setNotice(r.notice);
  };

  const undo = async () => {
    if (!notice) return;
    const n = notice;
    setNotice(null);
    setLayout(await undoNotice(deps, n.undo));
  };

  const photoKey = edit.photo ? itemId(edit.photo) : null;
  const hasHistogram = edit.histogram !== null;
  const ready = layout !== null;

  // A tip is looked for once per photo, when its first histogram arrives (S12 §2.1 item 4).
  useEffect(() => {
    if (!learning || !hasHistogram || photoKey === null || !ready || !edit.photo || run.tipPhotos.has(photoKey)) return;
    run.tipPhotos.add(photoKey);
    if (run.tipsCounted >= TIPS_PER_RUN) return;
    let dead = false;
    const allowed = (t: TipId) => !run.dismissed.includes(t);
    (async () => {
      let found = edit.histogram ? histogramTips(edit.histogram).find(allowed) : undefined;
      if (!found && allowed("tip.high_iso_noise") && edit.photo?.path) {
        const meta = await commands.libraryMetadata({ path: edit.photo.path }).catch(() => null);
        if (meta && isoTrigger(meta.iso, readNumber(edit.doc, { id: "detail.nr.luma" }))) found = "tip.high_iso_noise";
      }
      if (!dead && found) setTip({ id: found });
    })();
    return () => {
      dead = true;
      setTip(null);
    };
    // The photo's first histogram is the trigger; later histograms of the same photo must not restart it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [photoKey, hasHistogram, learning, ready]);

  // A tip counts toward the cap once it has been on screen for a second.
  useEffect(() => {
    if (tip === null) return;
    const t = setTimeout(() => {
      run.tipsCounted += 1;
    }, TIP_VISIBLE_MS);
    return () => clearTimeout(t);
  }, [tip]);

  const tipTarget = tip ? TIP_CONTROL[tip.id] : null;
  const tipHidden =
    tipTarget !== null && layout !== null && !frontIds(tipTarget.group, layout).includes(tipTarget.control) && !more[tipTarget.group];
  const dismissTip = useCallback(
    (forever: boolean) => {
      if (tip && forever) {
        run.dismissed = [...run.dismissed, tip.id];
        commands.localSet({ key: "tips_dismissed", value: run.dismissed }).catch((e) => deps.fail(e));
      }
      setTip(null);
    },
    [tip, commands, deps],
  );
  const tipNode = useMemo(() => {
    if (tip === null || tipTarget === null) return null;
    return (
      <span className="flex flex-wrap items-center gap-2">
        <span>{text(tip.id)?.text}</span>
        {tipHidden && (
          <button type="button" className={btn} onClick={() => openMore(tipTarget.group, true)}>
            {text("tip.show_it")?.text}
          </button>
        )}
        <button type="button" className={btn} onClick={() => dismissTip(true)}>
          {text("tip.dont_show_again")?.text}
        </button>
        <button type="button" className={btn} aria-label="Close tip" onClick={() => dismissTip(false)}>
          ×
        </button>
      </span>
    );
  }, [tip, tipTarget, tipHidden, openMore, dismissTip]);
  useEffect(() => {
    help.tip(tipNode);
    return () => help.tip(null);
  }, [help, tipNode]);

  if (layout === null) return <aside aria-label="Adjustments" className="flex flex-col gap-3 p-3" />;

  const customise = CONTROLS.filter((c) => c.group !== null);
  return (
    <aside aria-label="Adjustments" className="flex flex-col gap-3 overflow-auto p-3">
      <div className="flex items-center justify-between">
        <b>Adjustments</b>
        <button type="button" className={btn} aria-expanded={menuOpen} onClick={() => setMenuOpen((v) => !v)}>
          Panel menu
        </button>
      </div>
      {menuOpen && (
        <div className="flex flex-col gap-2 rounded border border-rf-line p-2">
          <label className="flex items-center justify-between gap-2">
            <span>Learning mode</span>
            <input
              type="checkbox"
              role="switch"
              checked={learning}
              className="size-5 accent-rf-accent"
              onChange={() => {
                void app.setSetting("learning_mode", !learning).then((err) => err && deps.fail(err));
              }}
            />
          </label>
          <button type="button" className={btn} onClick={() => void bulk("show")}>
            Show everything
          </button>
          <button type="button" className={btn} onClick={() => void bulk("reset")}>
            Reset layout
          </button>
          <details>
            <summary className="cursor-default">Customise</summary>
            <ul className="flex flex-col gap-1">
              {customise.map((c) => {
                const on = c.group !== null && frontIds(c.group, layout).includes(c.id);
                return (
                  <li key={c.id}>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={on}
                        className="size-4 accent-rf-accent"
                        onChange={() => change((l) => (on ? unpin(l, c.id) : pin(l, c.id)))}
                      />
                      <span>{c.label}</span>
                    </label>
                  </li>
                );
              })}
            </ul>
          </details>
        </div>
      )}
      {notice && (
        <div role="status" className="flex flex-wrap items-center gap-2 rounded border border-rf-line bg-rf-bg p-2">
          <span>{notice.text}</span>
          <button type="button" className={btn} onClick={() => void undo()}>
            Undo
          </button>
          <button type="button" className={btn} onClick={() => setNotice(null)}>
            Close
          </button>
        </div>
      )}
      {edit.disabled !== null && <p className="text-rf-muted">{edit.disabled}</p>}
      {GROUP_IDS.map((g) => {
        const front = frontIds(g, layout);
        const rest = moreIds(g, layout);
        const open = more[g] === true;
        return (
          <section key={g} aria-label={GROUP_LABEL[g]} className="flex flex-col gap-2">
            <h3 className="font-medium">{GROUP_LABEL[g]}</h3>
            {front.map((id) => {
              const c = byId(id);
              return c && <Row key={id} control={c} front learning={learning} onPin={() => change((l) => pin(l, id))} onUnpin={() => change((l) => unpin(l, id))} />;
            })}
            <button type="button" className={`${btn} self-start`} aria-expanded={open} onClick={() => openMore(g, !open)}>
              More
            </button>
            {open &&
              rest.map((id) => {
                const c = byId(id);
                return c && <Row key={id} control={c} front={false} learning={learning} onPin={() => change((l) => pin(l, id))} onUnpin={() => change((l) => unpin(l, id))} />;
              })}
          </section>
        );
      })}
    </aside>
  );
}
