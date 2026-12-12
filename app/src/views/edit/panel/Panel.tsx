// SPDX-License-Identifier: GPL-3.0-or-later
// The Edit view's right panel (S10 §2.2, §2.4; S12 §2.1): controls by group, an adaptive front list, "More",
// the Panel menu, notices with Undo, learning-mode help, "?" and tips.
import { ChevronRight, SlidersHorizontal, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { IconButton } from "../../../components/IconButton";
import { btn, SUMMARY } from "../../../components/ui";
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

const small = `${btn} min-h-6 px-2 text-xs`;
/** Groups open at start: the two the mockup shows unfolded. */
const OPEN: GroupId[] = ["light", "colour"];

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
          <button type="button" className={small} onClick={() => openMore(tipTarget.group, true)}>
            {text("tip.show_it")?.text}
          </button>
        )}
        <button type="button" className="text-rf-info underline" onClick={() => dismissTip(true)}>
          {text("tip.dont_show_again")?.text}
        </button>
        <IconButton icon={X} label="Close tip" className="ml-auto" onClick={() => dismissTip(false)} />
      </span>
    );
  }, [tip, tipTarget, tipHidden, openMore, dismissTip]);
  useEffect(() => {
    help.tip(tipNode);
    return () => help.tip(null);
  }, [help, tipNode]);

  if (layout === null) return <aside aria-label="Adjustments" className="flex flex-col" />;

  const customise = CONTROLS.filter((c) => c.group !== null);
  return (
    <aside aria-label="Adjustments" className="relative flex flex-col">
      <div className="flex items-center justify-between border-b border-rf-line py-1 pr-1.5 pl-2.5">
        <b className="text-xs font-semibold text-rf-muted">Adjustments</b>
        <IconButton icon={SlidersHorizontal} label="Panel menu" aria-expanded={menuOpen} onClick={() => setMenuOpen((v) => !v)} />
      </div>
      {menuOpen && (
        <div className="flex flex-col gap-1.5 border-b border-rf-line bg-rf-bg p-2.5">
          <label className="flex items-center justify-between gap-2">
            <span>Learning mode</span>
            <input
              type="checkbox"
              role="switch"
              checked={learning}
              className="size-4 accent-rf-accent"
              onChange={() => {
                void app.setSetting("learning_mode", !learning).then((err) => err && deps.fail(err));
              }}
            />
          </label>
          <div className="flex gap-1.5">
            <button type="button" className={small} onClick={() => void bulk("show")}>
              Show everything
            </button>
            <button type="button" className={small} onClick={() => void bulk("reset")}>
              Reset layout
            </button>
          </div>
          <details>
            <summary className="cursor-default">Customise</summary>
            <ul className="flex max-h-60 flex-col gap-0.5 overflow-auto pt-1">
              {customise.map((c) => {
                const on = c.group !== null && frontIds(c.group, layout).includes(c.id);
                return (
                  <li key={c.id}>
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        checked={on}
                        className="size-3.5 accent-rf-accent"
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
        <div role="status" className="flex flex-wrap items-center gap-1.5 border-b border-rf-line bg-rf-bg px-2.5 py-2 text-xs">
          <span>{notice.text}</span>
          <button type="button" className={small} onClick={() => void undo()}>
            Undo
          </button>
          <button type="button" className={small} onClick={() => setNotice(null)}>
            Close
          </button>
        </div>
      )}
      {edit.disabled !== null && <p className="px-2.5 py-2 text-rf-muted">{edit.disabled}</p>}
      {GROUP_IDS.map((g) => {
        const front = frontIds(g, layout);
        const rest = moreIds(g, layout);
        const open = more[g] === true;
        return (
          <section key={g} aria-label={GROUP_LABEL[g]}>
            <details open={OPEN.includes(g)} className="group border-b border-rf-line">
              <summary className={SUMMARY}>
                <ChevronRight size={12} aria-hidden="true" className="text-rf-muted transition-transform group-open:rotate-90" />
                <h3 className="font-semibold">{GROUP_LABEL[g]}</h3>
              </summary>
              <div className="flex flex-col gap-0.5 pb-2">
                {front.map((id) => {
                  const c = byId(id);
                  return c && <Row key={id} control={c} front learning={learning} onPin={() => change((l) => pin(l, id))} onUnpin={() => change((l) => unpin(l, id))} />;
                })}
                <button
                  type="button"
                  className="mx-2.5 my-0.5 min-h-6 self-start text-xs text-rf-info hover:underline"
                  aria-expanded={open}
                  onClick={() => openMore(g, !open)}
                >
                  More
                </button>
                {open &&
                  rest.map((id) => {
                    const c = byId(id);
                    return c && <Row key={id} control={c} front={false} learning={learning} onPin={() => change((l) => pin(l, id))} onUnpin={() => change((l) => unpin(l, id))} />;
                  })}
              </div>
            </details>
          </section>
        );
      })}
    </aside>
  );
}
