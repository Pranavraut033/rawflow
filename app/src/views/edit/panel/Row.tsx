// SPDX-License-Identifier: GPL-3.0-or-later
// One control in the panel: its editor, the learning-mode hover text, the "?" popover and the context menu.
import { CircleHelp } from "lucide-react";
import { useState } from "react";
import { btn } from "../../../components/ui";
import type { Control } from "../../../controls";
import { useHelp } from "../../../state/help";
import { helpLine } from "../../../text";
import { useEdit } from "../context";
import { useCommitFrom, useLatestEdit } from "./common";
import { ActionButton, Curve, Hsl, RotateButtons, SplitTone, Switch, WbChoice } from "./Composites";
import { ExplainPopover } from "./ExplainPopover";
import type { HslTab } from "./explain";
import { fieldsOf, resetControl, sameDoc } from "./fields";
import { Slider } from "./Slider";

interface Props {
  control: Control;
  /** In the group's front list (so the menu offers Unpin) rather than under "More". */
  front: boolean;
  learning: boolean;
  onPin(): void;
  onUnpin(): void;
}

const TAB_TEXT: Record<HslTab, string> = { h: "basic.hsl.tab_hue", s: "basic.hsl.tab_saturation", l: "basic.hsl.tab_luminance" };

function Body({ c, off, tab, onTab }: { c: Control; off: boolean; tab: HslTab; onTab(t: HslTab): void }) {
  switch (c.kind) {
    case "auto":
    case "crop":
    case "wb_picker":
      return (
        <ActionButton action={c.kind === "auto" ? "edit.auto" : c.kind === "crop" ? "tool.crop" : "tool.wb_picker"} disabled={off}>
          {c.label}
        </ActionButton>
      );
    case "rotate":
      return (
        <div className="flex items-center justify-between gap-2">
          <span>{c.label}</span>
          <RotateButtons disabled={off} />
        </div>
      );
    case "curve":
      return (
        <>
          <h4 className="text-rf-muted">{c.label}</h4>
          <Curve disabled={off} />
        </>
      );
    case "hsl":
      return (
        <>
          <h4 className="text-rf-muted">{c.label}</h4>
          <Hsl tab={tab} onTab={onTab} disabled={off} />
        </>
      );
    case "split_tone":
      return (
        <>
          <h4 className="text-rf-muted">{c.label}</h4>
          <SplitTone disabled={off} />
        </>
      );
  }
  if (c.id === "basic.wb_preset") return <WbChoice label={c.label} disabled={off} />;
  if (typeof c.default === "boolean") return <Switch id={c.id} label={c.label} dflt={c.default} disabled={off} />;
  if (c.range && c.step !== undefined) {
    const fallback = typeof c.default === "number" ? c.default : undefined;
    return <Slider spec={{ id: c.id, usageId: c.id, label: c.label, range: c.range, step: c.step, fallback }} disabled={off} />;
  }
  return null;
}

export function Row({ control: c, front, learning, onPin, onUnpin }: Props) {
  const { disabled } = useEdit();
  const edit = useLatestEdit();
  const commitFrom = useCommitFrom();
  const help = useHelp();
  const [open, setOpen] = useState(false);
  const [menu, setMenu] = useState(false);
  const [tab, setTab] = useState<HslTab>("h");
  const off = disabled !== null;
  const textKey = c.id === "basic.hsl" ? TAB_TEXT[tab] : c.id;

  const hover = () => {
    if (learning) help.hover(c.id, helpLine(textKey) ?? "");
  };
  const leave = () => {
    if (learning) help.hover(null, "");
  };
  const resettable = fieldsOf(c.id).length > 0;
  const reset = () => {
    setMenu(false);
    const next = resetControl(edit.current.doc, c.id);
    if (!sameDoc(next, edit.current.doc)) commitFrom(c.id, next);
  };

  return (
    <div
      data-control={c.id}
      className="flex flex-col gap-1 px-2.5"
      onMouseEnter={hover}
      onMouseLeave={leave}
      onFocus={hover}
      onBlur={leave}
      onContextMenu={(e) => {
        e.preventDefault();
        setMenu(true);
      }}
    >
      <div className="flex items-center gap-0.5">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <Body c={c} off={off} tab={tab} onTab={setTab} />
        </div>
        {learning && c.kind !== "auto" && (
          <button
            type="button"
            className="grid size-6 shrink-0 place-items-center self-start rounded-md text-rf-muted hover:bg-rf-line hover:text-rf-text aria-expanded:text-rf-info"
            aria-label={`Explain ${c.label}`}
            title={`Explain ${c.label}`}
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
          >
            <CircleHelp size={13} aria-hidden="true" />
          </button>
        )}
      </div>
      {menu && (
        <div
          role="menu"
          aria-label={`${c.label} menu`}
          className="flex gap-1 pb-1"
          onKeyDown={(e) => {
            if (e.key !== "Escape") return;
            e.preventDefault();
            e.stopPropagation();
            setMenu(false);
          }}
          onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && setMenu(false)}
        >
          {resettable && (
            <button type="button" role="menuitem" className={`${btn} min-h-6 text-xs`} disabled={off} autoFocus onClick={reset}>
              Reset
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className={`${btn} min-h-6 text-xs`}
            autoFocus={!resettable}
            onClick={() => {
              setMenu(false);
              (front ? onUnpin : onPin)();
            }}
          >
            {front ? "Unpin" : "Pin"}
          </button>
        </div>
      )}
      {learning && open && <ExplainPopover id={c.id} label={c.label} tab={tab} onClose={() => setOpen(false)} />}
    </div>
  );
}
