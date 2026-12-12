// SPDX-License-Identifier: GPL-3.0-or-later
// The bottom strip: one tab stop, ← → change the photo (Edit does that), click selects, ⇧-click a range, ⌘-click toggles.
import { forwardRef, type MouseEvent } from "react";
import type { Item } from "../../bindings/Item";
import { itemId } from "../../state/doc";
import { itemStates, useThumbnail } from "../Library";

function Thumb({ item, selected, active, tabStop, onClick }: { item: Item; selected: boolean; active: boolean; tabStop: boolean; onClick(e: MouseEvent): void }) {
  const { src, ref } = useThumbnail(item.key);
  const states = itemStates(item);
  const label = [item.name, ...states].join(", ");
  return (
    <div
      ref={ref}
      role="option"
      aria-selected={selected}
      aria-current={active ? "true" : undefined}
      aria-label={label}
      title={label}
      tabIndex={tabStop ? 0 : -1}
      onClick={onClick}
      className={`relative flex h-full w-24 shrink-0 items-center justify-center overflow-hidden rounded-sm bg-rf-photo-surround ${
        active ? "outline-2 outline-offset-1 outline-rf-info" : selected ? "outline-1 outline-rf-info" : ""
      }`}
    >
      {src && <img src={src} alt="" className="max-h-full max-w-full" />}
      {states.length > 0 && <span className="absolute right-0.5 bottom-0.5 rounded-sm bg-rf-bg px-1 text-[10px] leading-4 text-rf-text">{states[0]}</span>}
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
      className="flex h-[84px] gap-1 overflow-x-auto border-t border-rf-line bg-rf-surface px-2 py-1.5"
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
