// SPDX-License-Identifier: GPL-3.0-or-later
// The photo on `photo-surround`: base thumbnail first, then the render; banner, spinner, offline badge,
// the before/after divider, the crop frame and the white-balance picker target.
// ponytail: the stage is a size container so the photo fits by 100cqw/100cqh; % max-height did not resolve in the auto-height frame.
import { useEffect, useRef, type KeyboardEvent, type PointerEvent } from "react";
import { useHelp } from "../../state/help";
import type { Item } from "../../bindings/Item";
import { Banner } from "../../components/Banner";
import { chip } from "../../components/ui";
import { readGeometry } from "../../state/doc";
import { itemStates, useThumbnail } from "../Library";
import { Crop } from "./Crop";
import { inscribe, viewTransform } from "./viewMath";
import type { Session } from "./session";

const DIVIDER_STEP = 0.05;

/**
 * While straighten moves faster than renders arrive, the frame on screen is turned and scaled by CSS to the angle
 * asked for, so the drag is smooth; each render then replaces it. The core maps output to source by R(θ), so the
 * picture turns by −Δ on screen; at Fit a smaller inscribed crop is shown larger, by k(drawn) / k(wanted).
 */
export function straightenPreview(want: number, drawn: number, cv: { width: number; height: number } | null): string | undefined {
  const d = want - drawn;
  if (Math.abs(d) < 0.001 || !cv || cv.width <= 0 || cv.height <= 0) return undefined;
  const ratio = Math.max(cv.width, cv.height) / Math.min(cv.width, cv.height);
  return `rotate(${-d}deg) scale(${inscribe(drawn, ratio) / inscribe(want, ratio)})`;
}

/** S05-A27: the divider stays inside 0..1 (a drag to 1.4 gives 1.0). */
export const clampDivider = (x: number) => (Number.isFinite(x) ? Math.min(1, Math.max(0, x)) : 0.5);

export function Canvas({ item, s }: { item: Item; s: Session }) {
  const { src: thumb } = useThumbnail(item.key, true);
  const frame = useRef<HTMLDivElement>(null);
  const help = useHelp();
  const { view, divider } = s;
  const stage = s.stage;
  // The picker is driven by Enter on the photo, so focus goes there.
  useEffect(() => {
    if (view.picking) stage.current?.focus();
  }, [view.picking, stage]);
  const alt = [item.name, ...itemStates(item)].join(", ");
  const showBefore = view.hold || view.split;
  const geometry = readGeometry(s.api.doc);
  const turn = straightenPreview(geometry.straighten ?? 0, s.drawnAngle, s.mainCanvas.current);
  const g = s.geo();
  const move = g ? viewTransform(s.drawnView, view, g.o, g.vw, g.vh, window.devicePixelRatio || 1) : undefined;
  const transform = [move, turn].filter(Boolean).join(" ") || undefined;
  const free = !view.cropping && !view.picking && !view.levelling;

  // Figma-style navigation: scroll pans, ⇧-scroll pans sideways, ⌘-scroll or a trackpad pinch zooms about the pointer.
  const nav = useRef(s);
  nav.current = s;
  useEffect(() => {
    const el = stage.current;
    if (!el) return;
    const dpr = () => window.devicePixelRatio || 1;
    const fromCentre = (x: number, y: number): [number, number] => {
      const r = el.getBoundingClientRect();
      return [(x - r.left - r.width / 2) * dpr(), (y - r.top - r.height / 2) * dpr()];
    };
    const wheel = (e: WheelEvent) => {
      const n = nav.current;
      if (n.status === "none" || n.view.cropping) return;
      e.preventDefault();
      if (e.ctrlKey || e.metaKey) {
        const f = Math.min(2, Math.max(0.5, Math.exp(-e.deltaY * 0.01)));
        n.zoomAround(f, ...fromCentre(e.clientX, e.clientY));
      } else {
        const [dx, dy] = e.shiftKey && e.deltaX === 0 ? [e.deltaY, 0] : [e.deltaX, e.deltaY];
        n.panPx(dx * dpr(), dy * dpr());
      }
    };
    // WebKit (the macOS window) reports a pinch as gesture events, not as ⌘-wheel.
    let last = 1;
    const gStart = (e: Event) => {
      e.preventDefault();
      last = 1;
    };
    const gChange = (e: Event) => {
      const ge = e as Event & { scale: number; clientX: number; clientY: number };
      e.preventDefault();
      const n = nav.current;
      if (n.status === "none" || n.view.cropping || !ge.scale) return;
      n.zoomAround(ge.scale / last, ...fromCentre(ge.clientX, ge.clientY));
      last = ge.scale;
    };
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("gesturestart", gStart);
    el.addEventListener("gesturechange", gChange);
    return () => {
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("gesturestart", gStart);
      el.removeEventListener("gesturechange", gChange);
    };
  }, [stage]);
  /** Drag pans when zoomed in and no tool takes the pointer: the picture follows the hand. */
  const drag = useRef<{ x: number; y: number } | null>(null);
  const grabbing = free && view.zoom !== "fit";

  const fraction = (e: { clientX: number; clientY: number }): [number, number] | null => {
    const r = frame.current?.getBoundingClientRect();
    if (!r || r.width <= 0 || r.height <= 0) return null;
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height];
  };

  const dragDivider = (e: PointerEvent) => {
    const f = fraction(e);
    if (f && e.buttons === 1) s.setDivider(clampDivider(f[0]));
  };
  const keyDivider = (e: KeyboardEvent) => {
    const d = e.key === "ArrowLeft" ? -DIVIDER_STEP : e.key === "ArrowRight" ? DIVIDER_STEP : 0;
    if (!d) return;
    e.preventDefault(); // the photo does not change (S10 §2.5)
    s.setDivider(clampDivider(Math.round((divider + d) * 100) / 100));
  };

  return (
    <div
      ref={s.stage}
      tabIndex={0}
      role="group"
      aria-label="Photo"
      className={`relative flex min-h-0 min-w-0 flex-1 items-center justify-center overflow-hidden bg-rf-photo-surround p-2 [container-type:size] ${grabbing ? (drag.current ? "cursor-grabbing" : "cursor-grab") : ""}`}
      onPointerDown={(e) => {
        if (!grabbing || e.button !== 0) return;
        drag.current = { x: e.clientX, y: e.clientY };
        e.currentTarget.setPointerCapture?.(e.pointerId);
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        const dpr = window.devicePixelRatio || 1;
        s.panPx(-(e.clientX - d.x) * dpr, -(e.clientY - d.y) * dpr);
        drag.current = { x: e.clientX, y: e.clientY };
      }}
      onPointerUp={() => (drag.current = null)}
      onPointerCancel={() => (drag.current = null)}
      onKeyDown={(e) => {
        // Enter picks the centre of the view (S10 §2.5): the picture's centre at Fit, else where the view is centred.
        if (view.picking && e.key === "Enter" && e.target === e.currentTarget) {
          const [u, v] = view.zoom === "fit" ? [0.5, 0.5] : view.center;
          s.pickWhite(u, v);
        }
      }}
    >
      {!s.drawn && thumb && <img src={thumb} alt={alt} className="max-h-[100cqh] max-w-[100cqw] object-contain" />}
      <div ref={frame} className={`relative max-h-full max-w-full ${view.levelling ? "overflow-hidden" : ""} ${s.drawn ? "grid" : "hidden"}`}>
        <canvas
          ref={s.mainCanvas}
          style={transform ? { transform } : undefined}
          role="img"
          aria-label={`${alt}, edited preview`}
          aria-hidden={!s.drawn}
          className="col-start-1 row-start-1 max-h-[100cqh] max-w-[100cqw] object-contain"
        />
        <canvas
          ref={s.beforeCanvas}
          aria-hidden="true"
          className={`col-start-1 row-start-1 max-h-[100cqh] max-w-[100cqw] object-contain ${showBefore ? "" : "hidden"}`}
          style={view.split && !view.hold ? { clipPath: `inset(0 ${(1 - divider) * 100}% 0 0)` } : undefined}
        />
        {view.split && !view.hold && (
          <div
            role="slider"
            tabIndex={0}
            aria-label="Before and after divider"
            aria-valuemin={0}
            aria-valuemax={1}
            aria-valuenow={divider}
            aria-valuetext={`${Math.round(divider * 100)} % before`}
            className="absolute inset-y-0 -ml-1 w-2 cursor-col-resize bg-rf-text"
            style={{ left: `${divider * 100}%` }}
            onPointerDown={(e) => e.currentTarget.setPointerCapture?.(e.pointerId)}
            onPointerMove={dragDivider}
            onKeyDown={keyDivider}
          />
        )}
        {view.levelling && (
          // Alignment grid while straightening: thirds plus a finer 1/12 grid (pointer events pass through).
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0"
            style={{
              backgroundImage:
                "linear-gradient(to right, rgb(255 255 255 / 0.55) 1px, transparent 1px), linear-gradient(to bottom, rgb(255 255 255 / 0.55) 1px, transparent 1px), linear-gradient(to right, rgb(255 255 255 / 0.18) 1px, transparent 1px), linear-gradient(to bottom, rgb(255 255 255 / 0.18) 1px, transparent 1px)",
              backgroundSize: "33.333% 33.333%, 33.333% 33.333%, 8.333% 8.333%, 8.333% 8.333%",
            }}
          />
        )}
        {view.cropping && (
          <Crop
            initial={geometry.crop}
            onConfirm={s.confirmCrop}
            onCancel={() => s.setView({ cropping: false })}
          />
        )}
        {view.picking && (
          <div
            aria-hidden="true"
            className="absolute inset-0 cursor-crosshair"
            onClick={(e) => {
              // The picker takes a spot of the whole picture; a click on a zoomed view would map to the wrong one.
              if (view.zoom !== "fit") return help.error("Press Enter to pick the centre of the view, or zoom to Fit to click.");
              const f = fraction(e);
              if (f) s.pickWhite(Math.min(1, Math.max(0, f[0])), Math.min(1, Math.max(0, f[1])));
            }}
          />
        )}
      </div>
      <div className="absolute bottom-2 left-2 flex gap-2">
        {s.offline && <span className={chip}>⚠ Offline</span>}
        {view.picking && <span className={chip}>Click a grey area, or press Enter for the centre</span>}
        {s.spinner && (
          <span role="status" className={chip}>
            Rendering…
          </span>
        )}
      </div>
      {(s.banner || s.status === "newer" || s.status === "unreadable") && (
        <Banner
          text={s.banner ?? s.api.disabled ?? ""}
          action={s.status === "unreadable" ? { label: "Reset", onClick: s.reset } : undefined}
        />
      )}
    </div>
  );
}
