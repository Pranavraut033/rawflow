// SPDX-License-Identifier: GPL-3.0-or-later
// The bottom strip: one tab stop, ← → change the photo (Edit does that), click selects, ⇧-click a range, ⌘-click toggles.
import { forwardRef, type MouseEvent } from "react";
import type { Item } from "../../bindings/Item";
import { chip } from "../../components/ui";
import { itemId } from "../../state/doc";
import { itemStates, useThumbnail } from "../Library";

function Thumb({ item, selected, active, tabStop, onClick }: { item: Item; selected: boolean; active: boolean; tabStop: boolean; onClick(e: MouseEvent): void }) {
  const { src, ref } = useThumbnail(item.key);
  const states = itemStates(item);
  return (
    <div
      ref={ref}
      role="option"
      aria-selected={selected}
      aria-current={active ? "true" : undefined}
      aria-label={[item.name, ...states].join(", ")}
      tabIndex={tabStop ? 0 : -1}
      onClick={onClick}
      className={`flex w-28 shrink-0 flex-col border bg-rf-surface ${active ? "border-rf-text outline-2 outline-rf-accent" : selected ? "border-rf-accent" : "border-rf-line"}`}
    >
      <div className="flex h-14 items-center justify-center bg-rf-photo-surround">
        {src && <img src={src} alt="" className="max-h-full max-w-full" />}
      </div>
      <span className="truncate px-1 text-xs">{item.name}</span>
      {states.length > 0 && <span className={chip}>{states[0]}</span>}
    </div>
  );
}

export const Filmstrip = forwardRef<
  HTMLDivElement,
  { items: Item[]; activeId: string | null; selected: Set<string>; onPick(id: string, e: MouseEvent): void }
>(function Filmstrip({ items, activeId, selected, onPick }, ref) {
  const cur = items.findIndex((i) => itemId(i) === activeId);
  return (
    <div
      ref={ref}
      role="listbox"
      aria-label="Filmstrip"
      aria-orientation="horizontal"
      aria-multiselectable="true"
      className="flex gap-2 overflow-x-auto border-t border-rf-line bg-rf-surface p-2"
    >
      {items.map((item, i) => {
        const id = itemId(item);
        return (
          <Thumb
            key={id}
            item={item}
            selected={selected.has(id)}
            active={id === activeId}
            tabStop={cur < 0 ? i === 0 : i === cur}
            onClick={(e) => onPick(id, e)}
          />
        );
      })}
    </div>
  );
});
