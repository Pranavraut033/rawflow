// SPDX-License-Identifier: GPL-3.0-or-later
// The raw preview frame of S09 §3.6: 32-byte little-endian header, then RGBA8.

export const FRAME_HEADER_BYTES = 32;

export interface ParsedFrame {
  requestId: number;
  session: number;
  width: number;
  height: number;
  kind: "main" | "hover" | "explain" | "look";
  backend: "gpu" | "cpu";
  embedded: boolean;
  /** Core-side time from entry into the call to the bytes being ready. */
  ms: number;
  /** A view into the received buffer (no copy). */
  rgba: Uint8ClampedArray<ArrayBuffer>;
}

export interface FrameError {
  error: string;
}

const KINDS = ["main", "hover", "explain", "look"] as const;
const BACKENDS = ["gpu", "cpu"] as const;

/** The newest request id drawn per frame kind, for one session (S09 §2 item 7). */
export interface FrameOrder {
  session: number | null;
  last: Partial<Record<ParsedFrame["kind"], number>>;
}

export const noFrames: FrameOrder = { session: null, last: {} };

/**
 * Whether to draw `f`: only a frame of the active session, and only one whose id is higher than the
 * newest drawn for the same (session, kind). Returns the order to keep when it is drawn, null to drop it.
 */
export function acceptFrame(
  order: FrameOrder,
  activeSession: number | null,
  f: Pick<ParsedFrame, "session" | "requestId" | "kind">,
): FrameOrder | null {
  if (f.session !== activeSession) return null;
  const last = order.session === f.session ? order.last : {};
  const prev = last[f.kind];
  if (prev !== undefined && f.requestId <= prev) return null;
  return { session: f.session, last: { ...last, [f.kind]: f.requestId } };
}

/** Never throws: a bad buffer comes back as `{ error }` so React code can show it. */
export function parseFrame(buf: ArrayBuffer): ParsedFrame | FrameError {
  const f = frameAt(buf, 0);
  if ("error" in f) return f;
  if (buf.byteLength !== f.end) {
    return { error: `Preview frame has ${buf.byteLength} bytes, expected ${f.end}.` };
  }
  return f.frame;
}

/** Frames laid back to back (the look-thumbs command); each `rgba` is a view into `buf`. Never throws. */
export function parseFrames(buf: ArrayBuffer): ParsedFrame[] | FrameError {
  const frames: ParsedFrame[] = [];
  for (let at = 0; at < buf.byteLength; ) {
    const f = frameAt(buf, at);
    if ("error" in f) return f;
    frames.push(f.frame);
    at = f.end;
  }
  return frames;
}

/** The frame starting at byte `at`, and where it ends. */
function frameAt(buf: ArrayBuffer, at: number): { frame: ParsedFrame; end: number } | FrameError {
  if (buf.byteLength - at < FRAME_HEADER_BYTES) {
    return { error: `Preview frame too short (${buf.byteLength - at} bytes).` };
  }
  const v = new DataView(buf, at);
  const width = v.getUint32(16, true);
  const height = v.getUint32(20, true);
  const size = width * height * 4;
  const end = at + FRAME_HEADER_BYTES + size;
  if (end > buf.byteLength) {
    return { error: `Preview frame has ${buf.byteLength - at} bytes, expected ${FRAME_HEADER_BYTES + size}.` };
  }
  const kind = KINDS[v.getUint8(24)];
  const backend = BACKENDS[v.getUint8(25)];
  if (!kind || !backend) return { error: "Preview frame has an unknown kind or backend." };
  return {
    end,
    frame: {
      requestId: Number(v.getBigUint64(0, true)),
      session: Number(v.getBigUint64(8, true)),
      width,
      height,
      kind,
      backend,
      embedded: v.getUint8(26) === 1,
      ms: v.getFloat32(28, true),
      rgba: new Uint8ClampedArray(buf, at + FRAME_HEADER_BYTES, size),
    },
  };
}
