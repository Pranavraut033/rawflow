// SPDX-License-Identifier: GPL-3.0-or-later
// The "?" popover (S12 §2.1 item 3): the control's text and two renders of the photo with the control at each
// `push` value. The renders come from the explain command in their own lane; their documents are never committed.
import { useEffect, useMemo, useRef, useState } from "react";
import { btn } from "../../../components/ui";
import { errorCode, errorText, useApi } from "../../../ipc/client";
import { acceptFrame, noFrames, parseFrame, type ParsedFrame } from "../../../ipc/frame";
import { helpLine, text } from "../../../text";
import { useEdit } from "../context";
import { explainPlan, maxChannelDiff, NO_CHANGE_MAX, type HslTab } from "./explain";

/** How long the document must hold still before the renders are asked for again. */
export const EXPLAIN_QUIET_MS = 250;

/** Request ids of the explain lane; one counter for the app, so a later popover never reuses an id. */
let nextRequest = 0;

type Pane = { frame: ParsedFrame | null; updating: boolean };
const EMPTY: [Pane, Pane] = [
  { frame: null, updating: false },
  { frame: null, updating: false },
];

function FrameCanvas({ frame, label }: { frame: ParsedFrame; label: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (ctx && typeof ImageData !== "undefined") ctx.putImageData(new ImageData(frame.rgba, frame.width, frame.height), 0, 0);
  }, [frame]);
  return <canvas ref={ref} role="img" aria-label={label} width={frame.width} height={frame.height} className="max-w-full rounded border border-rf-line" />;
}

const valueText = (v: unknown, i: number): string => (typeof v === "number" || typeof v === "string" ? String(v) : `Look ${i + 1}`);

export function ExplainPopover({ id, label, tab, onClose }: { id: string; label: string; tab: HslTab; onClose(): void }) {
  const { commands } = useApi();
  const { doc, session } = useEdit();
  const [panes, setPanes] = useState<[Pane, Pane]>(EMPTY);
  const [same, setSame] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  const order = useRef(noFrames);
  const first = useRef(true);
  const docKey = JSON.stringify(doc);
  const plan = useMemo(() => explainPlan(id, JSON.parse(docKey), tab), [id, docKey, tab]);
  const tabKey = id === "basic.hsl" ? `basic.hsl.tab_${{ h: "hue", s: "saturation", l: "luminance" }[tab]}` : id;

  useEffect(() => {
    if (session === null || plan === null) return;
    let stale = false;
    // The first ask goes at once; later ones wait for the document to hold still (a drag, a retry).
    const delay = first.current ? 0 : EXPLAIN_QUIET_MS;
    first.current = false;
    const timer = setTimeout(async () => {
      setPanes((p) => [
        { ...p[0], updating: true },
        { ...p[1], updating: true },
      ]);
      const got: ParsedFrame[] = [];
      for (const [i, d] of plan.docs.entries()) {
        try {
          // One after the other: the lane is latest-wins, so a second request would supersede the first.
          const buf = await commands.previewExplain({ session, request_id: ++nextRequest, doc_json: JSON.stringify(d), view: plan.view });
          if (stale) return;
          const f = parseFrame(buf);
          if ("error" in f) return setFailure(f.error);
          const accepted = acceptFrame(order.current, session, f);
          if (!accepted) return;
          order.current = accepted;
          got.push(f);
        } catch (e) {
          if (stale) return;
          if (errorCode(e) === "E_PREVIEW_SUPERSEDED") {
            // Another explain took the lane: this pane says so and asks again when things are quiet.
            setPanes((p) => (i === 0 ? [{ ...p[0], updating: true }, p[1]] : [p[0], { ...p[1], updating: true }]));
            setAgain((n) => n + 1);
            return;
          }
          return setFailure(errorText(e));
        }
      }
      setFailure(null);
      const [a, b] = got;
      if (!a || !b) return;
      const unchanged = maxChannelDiff(a.rgba, b.rgba) <= NO_CHANGE_MAX;
      setSame(unchanged);
      setPanes(unchanged ? EMPTY : [{ frame: a, updating: false }, { frame: b, updating: false }]);
    }, delay);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [commands, session, plan, again]);

  const updating = text("help.updating")?.text ?? "";
  return (
    <div
      role="dialog"
      aria-label={`About ${label}`}
      className="flex flex-col gap-2 rounded border border-rf-line bg-rf-bg p-2"
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }}
    >
      <p>{helpLine(tabKey)}</p>
      {failure !== null && <p role="alert">{failure}</p>}
      {same && <p>{text("help.no_change")?.text}</p>}
      {!same && plan && (
        <div className="flex flex-wrap gap-2">
          {panes.map((p, i) => (
            <figure key={i} className="flex flex-col gap-1">
              {p.frame && <FrameCanvas frame={p.frame} label={`${label} ${valueText(plan.values[i], i)}`} />}
              <figcaption className="text-xs">
                {valueText(plan.values[i], i)}
                {p.updating && <span> {updating}</span>}
              </figcaption>
            </figure>
          ))}
        </div>
      )}
      <button type="button" className={btn} onClick={onClose}>
        Close
      </button>
    </div>
  );
}
