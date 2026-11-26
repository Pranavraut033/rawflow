#!/usr/bin/env python3
"""Check design/themes.json: WCAG contrast, neutral photo surround, status colours split by lightness.
Usage: python3 design/check_contrast.py [--md]   (exit 1 on any failure)"""
import json, sys, itertools, pathlib

def lin(c):
    c /= 255
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

def rgb(h):
    h = h.lstrip('#')
    return [int(h[i:i + 2], 16) for i in (0, 2, 4)]

def lum(h):
    r, g, b = map(lin, rgb(h))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b

def ratio(a, b):
    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)

def ok_l(h):  # OKLab lightness, 0..1
    r, g, b = map(lin, rgb(h))
    l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b) ** (1 / 3)
    m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b) ** (1 / 3)
    s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b) ** (1 / 3)
    return 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s

STATUS = ('info', 'warning', 'danger', 'success')
MIN_DL = 0.05  # min OKLab lightness gap between any two status colours

def check(t, hc):
    t = {**t, 'on-danger': '#ffffff'}  # danger button label is always white
    txt = 7.0 if hc else 4.5  # HC variants aim for AAA body text
    rules = [
        ('text/bg', 'text', 'bg', txt), ('text/surface', 'text', 'surface', txt),
        ('muted/bg', 'muted', 'bg', 4.5), ('muted/surface', 'muted', 'surface', 4.5),
        ('on-accent/accent', 'on-accent', 'accent', 4.5),
        ('white/danger-button', 'on-danger', 'danger-button', 4.5),
        ('line/bg (UI, 3:1)' if hc else 'line/bg (decor, 1.2:1)', 'line', 'bg', 3.0 if hc else 1.2),
    ] + [(f'{s}/{b}', s, b, 4.5) for s in STATUS for b in ('bg', 'surface')]
    out = [(n, round(ratio(t[a], t[b]), 2), m) for n, a, b, m in rules]
    fails = [n for n, r, m in out if r < m]
    r_, g_, b_ = rgb(t['photo-surround'])
    if not (r_ == g_ == b_):
        fails.append('photo-surround not neutral grey')
    ls = {s: ok_l(t[s]) for s in STATUS}
    gap = min(abs(ls[a] - ls[b]) for a, b in itertools.combinations(STATUS, 2))
    if gap < MIN_DL:
        fails.append(f'status lightness gap {gap:.3f} < {MIN_DL}')
    return out, fails, gap, ls

def main():
    themes = json.loads((pathlib.Path(__file__).parent / 'themes.json').read_text())['themes']
    md = '--md' in sys.argv
    bad = 0
    if md:
        print('| Theme | text/bg | muted/bg | on-accent/accent | min status ratio | status ΔL | result |')
        print('|---|---|---|---|---|---|---|')
    for th in themes:
        for v, t in th['variants'].items():
            out, fails, gap, ls = check(t, v == 'high-contrast')
            bad += bool(fails)
            r = dict((n, x) for n, x, _ in out)
            st = min(x for n, x, _ in out if n.split('/')[0] in STATUS)
            if md:
                print(f"| {th['name']} {v} | {r['text/bg']} | {r['muted/bg']} | {r['on-accent/accent']} | {st} | {gap:.3f} | {'pass' if not fails else 'FAIL'} |")
            else:
                print(f"{th['id']}/{v}: {'PASS' if not fails else 'FAIL ' + '; '.join(fails)}  "
                      f"(status L " + ' '.join(f'{k}={x:.2f}' for k, x in ls.items()) + ')')
                for n, x, m in out:
                    if x < m:
                        print(f'    {n}: {x} < {m}')
    sys.exit(1 if bad else 0)

if __name__ == '__main__':
    main()
