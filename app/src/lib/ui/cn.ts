// ponytail: plain join, no tailwind-merge. A caller's `class` is appended last but does NOT
// override a conflicting internal utility; add tailwind-merge if that's ever needed.
export const cn = (...xs: (string | false | null | undefined)[]) => xs.filter(Boolean).join(' ');
