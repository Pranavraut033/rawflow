// SPDX-License-Identifier: GPL-3.0-or-later
// Sketch code for v2-first-trip.html. Throwaway: it shows behaviour, it is not the app's logic.
const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
const still = matchMedia('(prefers-reduced-motion: reduce)');
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };

// ---------- icons (name: [path, the SF Symbol meant for the app])
const ICON = {
  light: ['M8 5a3 3 0 1 0 0 6 3 3 0 0 0 0-6M8 1v1.5M8 13.5V15M1 8h1.5M13.5 8H15M3 3l1 1M12 12l1 1M13 3l-1 1M4 12l-1 1', 'sun.max'],
  wb: ['M6.500 9V3a1.500 1.500 0 0 1 3 0v6a3 3 0 1 1-3 0M8 6v5', 'thermometer.medium'],
  colour: ['M8 1.500S3.500 6.500 3.500 10a4.500 4.500 0 0 0 9 0C12.500 6.500 8 1.500 8 1.500', 'drop'],
  detail: ['M8 2l5.500 11h-11zM8 6v4', 'triangle'],
  effects: ['M7 2l1.300 3.700L12 7 8.300 8.300 7 12 5.700 8.300 2 7l3.700-1.300zM12.500 10.500v4M10.500 12.500h4', 'sparkles'],
  fine: ['M2 4h6M12 4h2M2 12h2M8 12h6M10 2.500v3M6 10.500v3', 'slider.horizontal.3'],
  look: ['M6 2a4 4 0 1 0 0 8 4 4 0 0 0 0-8M10 6a4 4 0 1 1-4 4', 'camera.filters'],
  crop: ['M4 1v11h11M1 4h11v11', 'crop'],
  masks: ['M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2M8 2v12M8 5h4M8 8h6M8 11h4', 'circle.lefthalf.filled'],
  retouch: ['M3 10l7-7 3 3-7 7zM6 7l3 3', 'bandage'],
  history: ['M2.500 8a5.500 5.500 0 1 0 1.700-4M2 2v3h3M8 5v3.500l2 1', 'clock.arrow.circlepath'],
  details: ['M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2M8 7v4M8 4.800v.2', 'info.circle'],
  auto: ['M2 14l8-8M11 1v3M9.500 2.500h3M14 6v2M13 7h2', 'wand.and.stars'],
  reset: ['M3 8a5 5 0 1 0 1.500-3.500M3 2.500v3h3', 'arrow.counterclockwise'],
  undo: ['M6 3L3 6l3 3M3 6h6a4 4 0 0 1 0 8H7', 'arrow.uturn.backward'], redo: ['M10 3l3 3-3 3M13 6H7a4 4 0 0 0 0 8h2', 'arrow.uturn.forward'],
  flag: ['M4 14V2h8l-2 3 2 3H4', 'flag'], mark: ['M4 2h8v12l-4-3-4 3z', 'bookmark'],
  camera: ['M2 5h3l1-2h4l1 2h3v8H2zM8 6.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5', 'camera'], lens: ['M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2M8 5a3 3 0 1 0 0 6 3 3 0 0 0 0-6', 'camera.aperture'],
  date: ['M2 4h12v10H2zM2 7h12M5 2v3M11 2v3', 'calendar'], place: ['M8 1.500a4.500 4.500 0 0 0-4.500 4.500C3.500 9.500 8 14.500 8 14.500s4.500-5 4.500-8.500A4.500 4.500 0 0 0 8 1.500M8 4.500v3', 'mappin'], file: ['M4 1.500h5l3 3v10H4zM9 1.500v3h3', 'doc'],
  gear: ['M8 3.4a4.6 4.6 0 1 0 0 9.2 4.6 4.6 0 0 0 0-9.2M8 6.3a1.7 1.7 0 1 0 0 3.4 1.7 1.7 0 0 0 0-3.4M12.60 8.00L14.40 8.00M11.25 11.25L12.53 12.53M8.00 12.60L8.00 14.40M4.75 11.25L3.47 12.53M3.40 8.00L1.60 8.00M4.75 4.75L3.47 3.47M8.00 3.40L8.00 1.60M11.25 4.75L12.53 3.47', 'gearshape'], theme: ['M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2M8 2v12M8 5h4.500M8 8h6M8 11h4.500', 'circle.lefthalf.filled'],
  library: ['M2 5h12v9H2zM3.500 2.500h9M2 12l3.500-3.500 3 3 2-2 3.500 3', 'photo.on.rectangle'], cloud: ['M4.500 12.500a3 3 0 0 1-.300-6 4 4 0 0 1 7.700.800 2.600 2.600 0 0 1-.400 5.200z', 'cloud'], box: ['M8 2v7.500M5 6.500l3 3 3-3M2.500 10.500v3h11v-3', 'square.and.arrow.down'],
  person: ['M8 2.500a2.700 2.700 0 1 0 0 5.400 2.700 2.700 0 0 0 0-5.400M2.800 14a5.200 5.200 0 0 1 10.400 0', 'person'], folder: ['M1.500 4a1 1 0 0 1 1-1H6l1.500 2h6a1 1 0 0 1 1 1v6.500a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z', 'folder'], panel: ['M2 3h12v10H2zM10 3v10M11.500 6h1M11.500 8.500h1', 'sidebar.right'],
  help: ['M8 2a6 6 0 1 0 0 12A6 6 0 0 0 8 2M6.300 6.300a1.700 1.700 0 1 1 2.400 1.600c-.500.200-.700.500-.700 1.100M8 11.300v.100', 'questionmark.circle'], film: ['M2 3h12v10H2zM5 3v10M11 3v10M2 6.300h3M2 9.700h3M11 6.300h3M11 9.700h3', 'film'], copies: ['M5 5h9v9H5zM2 11V2h9', 'square.on.square'], licence: ['M4 1.500h8v13H4zM6 5h4M6 8h4M6 11h2', 'doc.text'],
};
const icon = n => `<svg class="i" viewBox="0 0 16 16" data-sf="${ICON[n][1]}" aria-hidden="true"><path d="${ICON[n][0]}"/></svg>`;

// ---------- small interactions shared by every page. Main feedback only: never over the photo, and never for a key pressed all day.
const bounce = e => still.matches || e?.animate([{ transform: 'scale(1)' }, { transform: 'scale(1.25)' }, { transform: 'scale(.94)' }, { transform: 'scale(1)' }], { duration: 360, easing: 'ease-out' });
const shake = e => still.matches || e.animate([0, -6, 5, -3, 2, 0].map(x => ({ transform: `translateX(${x}px)` })), { duration: 320, easing: 'ease-out' });
const TICK = '<svg class="i tick" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8.500l3.500 3.500L13 4.500"/></svg>';
const tickLine = (p, t, on) => { if (p.textContent === t && !!$('.tick', p) === !!on) return; p.textContent = t; if (on) p.insertAdjacentHTML('afterbegin', TICK); }; // the tick draws itself once, when the words first become true

// ---------- generated photos. Units: x from -.5 to .5 of the width, y in the same unit.
const SCENES = [
  { sky: ['#4f86b8', '#e9d9b8'], hill: '#5d7480', land: '#4c5d3c', sun: '#fff3c9', tilt: -2.1, dark: .50, cast: [1.12, 1, .80], noise: 12, lean: .16 },
  { sky: ['#cfe3f2', '#ffffff'], hill: '#b7c6cc', land: '#a9b58c', sun: '#ffffff', tilt: 1.4, dark: 1.12, cast: [.93, 1, 1.10], noise: 4, lean: .10 },
  { sky: ['#101a33', '#40507a'], hill: '#1f2a44', land: '#1d261f', sun: '#f2efe0', tilt: -.8, dark: .62, cast: [1, 1, 1], noise: 46, lean: .20 },
  { sky: ['#6f7f8c', '#c2c8c9'], hill: '#8d999c', land: '#66705c', sun: '#dfe3e2', tilt: 0, dark: .86, cast: [1.02, 1, .97], noise: 10, lean: .08, fog: 1 },
  { sky: ['#d56a4a', '#f7c884'], hill: '#6a4a58', land: '#43372f', sun: '#ffe2a0', tilt: 2.6, dark: .74, cast: [1.10, 1, .86], noise: 18, lean: .14 },
  { sky: ['#3f8fce', '#bfe1f5'], hill: '#5c8a94', land: '#5f8f45', sun: '#fffbe6', tilt: -.3, dark: .97, cast: [1, 1, 1], noise: 6, lean: .12 },
];
const rotP = ([x, y], d) => { const a = d * Math.PI / 180, c = Math.cos(a), s = Math.sin(a); return [x * c - y * s, x * s + y * c]; };
const HX = [-.36, .10], HB = .17, HT = -.10;                                   // the house: left and right wall, foot, eaves
const hp = (p, x, t) => [x * (1 - p.lean * t), HB + (HT - HB) * t];           // walls lean towards the middle as they rise
function shapes(p) {
  const circ = (cx, cy, r) => Array.from({ length: 40 }, (_, i) => [cx + r * Math.cos(i / 40 * 6.283), cy + r * Math.sin(i / 40 * 6.283)]);
  const s = { House: [hp(p, HX[0], 0), hp(p, HX[0], 1), hp(p, -.13, 1.62), hp(p, HX[1], 1), hp(p, HX[1], 0)], Tree: [...circ(.31, -.01, .085)], Sun: circ(.20, -.22, .04) };
  for (const k in s) s[k] = s[k].map(q => rotP(q, p.tilt));
  return s;
}
function draw(c, p, W) {
  const H = W * 2 / 3, g = c.getContext('2d', { willReadFrequently: true }); c.width = W; c.height = H;
  g.save(); g.translate(W / 2, H / 2); g.rotate(p.tilt * Math.PI / 180); g.scale(W, W);
  const poly = (pts, f) => { g.beginPath(); pts.forEach(q => g.lineTo(...q)); g.closePath(); g.fillStyle = f; g.fill(); };
  const sky = g.createLinearGradient(0, -.36, 0, .1); sky.addColorStop(0, p.sky[0]); sky.addColorStop(1, p.sky[1]); g.fillStyle = sky; g.fillRect(-.7, -.6, 1.4, 1);
  g.fillStyle = p.sun; g.beginPath(); g.arc(.20, -.22, .04, 0, 7); g.fill();
  [[.10, -.02, .5], [.06, .05, .9]].forEach(([amp, base, al], k) => { const pts = [[-.7, .3]]; for (let x = -.7; x <= .7; x += .01) pts.push([x, base - amp * (Math.abs(Math.sin(x * 5 + k * 2)) * .7 + Math.abs(Math.sin(x * 13 + k)) * .2)]); pts.push([.7, .3]); g.globalAlpha = al; poly(pts, p.hill); g.globalAlpha = 1; });
  g.fillStyle = p.sky[1]; g.globalAlpha = .75; g.fillRect(-.7, .08, 1.4, .1); g.globalAlpha = 1; g.fillStyle = '#fff8'; g.fillRect(-.7, .08, 1.4, .003);
  g.fillStyle = p.land; g.fillRect(-.7, .15, 1.4, .5);
  for (let i = 0; i < 260; i++) { const x = (i * .377 % 1.3) - .65, y = .16 + (i * .211 % .24); g.fillStyle = i % 2 ? '#0002' : '#fff1'; g.fillRect(x, y, .012 + y * .05, .002); }
  const wall = (a, b, t0, t1, f) => poly([hp(p, a, t0), hp(p, a, t1), hp(p, b, t1), hp(p, b, t0)], f);
  wall(HX[0], HX[1], 0, 1, '#dcdcdc'); poly([hp(p, HX[0] - .02, .98), hp(p, -.13, 1.62), hp(p, HX[1] + .02, .98)], '#7a4a3c');
  for (const t of [.12, .58]) for (let i = 0; i < 4; i++) { if (t < .2 && i === 2) { wall(-.13, -.07, 0, .38, '#4d3a30'); continue; } const x = HX[0] + .04 + i * .11; wall(x, x + .05, t, t + .28, '#3b4650'); wall(x + .023, x + .027, t, t + .28, '#eee'); }
  g.fillStyle = '#4b3a2a'; g.fillRect(.302, .04, .016, .15);
  g.fillStyle = p.land; g.beginPath(); g.arc(.31, -.01, .085, 0, 7); g.fill(); g.fillStyle = '#0003'; g.beginPath(); g.arc(.325, .005, .065, 0, 7); g.fill();
  if (p.fog) { g.fillStyle = '#d5dadb99'; g.fillRect(-.7, -.6, 1.4, 1.2); }
  g.restore();
  const im = g.getImageData(0, 0, W, H), d = im.data; for (let i = 0; i < d.length; i += 4) for (let k = 0; k < 3; k++) d[i + k] *= p.cast[k] * p.dark; g.putImageData(im, 0, 0);
}
const NAMES = i => `DSC0${7101 + i}.ARW`;
const small = SCENES.map(p => { const c = document.createElement('canvas'); draw(c, p, 360); return Object.assign(c, { url: c.toDataURL('image/jpeg', .85) }); });
// What Auto measures: brightness of the whole picture, and the colour of the wall that ought to be grey.
const MEASURE = small.map((c, i) => {
  const d = c.getContext('2d').getImageData(0, 0, 360, 240).data; let l = 0, hot = 0; const n = d.length / 4;
  for (let k = 0; k < d.length; k += 4) { const y = .3 * d[k] + .59 * d[k + 1] + .11 * d[k + 2]; l += y / n; if (y > 238) hot++; }
  const w = c.getContext('2d').getImageData(180 - 50, 122, 12, 6).data; let r = 0, b = 0; for (let k = 0; k < w.length; k += 4) { r += w[k]; b += w[k + 2]; }
  return { l, hot: hot / n, rb: Math.log2(r / b), noise: SCENES[i].noise, tilt: SCENES[i].tilt, fog: SCENES[i].fog };
});

// ---------- edits
const ZERO = { exp: 0, con: 0, hi: 0, sh: 0, temp: 0, tint: 0, vib: 0, sat: 0, sharp: 25, noise: 0, vig: 0, fade: 0, rot: 0, v: 0, h: 0, look: '', str: 100, asp: '3:2', lexp: 0 };
const LOOKS = { 'Warm Negative': { con: 8, temp: 22, fade: 18, sat: -6 }, 'Pastel': { con: -18, exp: .25, fade: 26, sat: -18 }, 'Deep Slide': { con: 28, sat: 22 }, 'Cool Morning': { temp: -24, con: 6, fade: 8 }, 'Plain Mono': { sat: -100, con: 14 } };
const PC = '%', R = (k, n, a, b, s = 1, u = '') => ({ k, n, a, b, s, u });
const SEC = [
  { id: 'light', n: 'Light', auto: 1, rows: [R('exp', 'Exposure', -3, 3, .05), R('con', 'Contrast', -100, 100), R('hi', 'Highlights', -100, 100), R('sh', 'Shadows', -100, 100)] },
  { id: 'wb', n: 'White balance', auto: 1, rows: [R('temp', 'Temperature', -100, 100), R('tint', 'Tint', -100, 100)] },
  { id: 'colour', n: 'Colour', rows: [R('vib', 'Vibrance', -100, 100), R('sat', 'Saturation', -100, 100)] },
  { id: 'detail', n: 'Detail', auto: 1, rows: [R('sharp', 'Sharpening amount', 0, 100), R('noise', 'Noise reduction', 0, 100)] },
  { id: 'effects', n: 'Effects', rows: [R('vig', 'Vignette', 0, 100), R('fade', 'Fade', 0, 100)] },
];
const GEO = [R('rot', 'Straighten', -15, 15, .1, '°'), R('v', 'Vertical', -60, 60), R('h', 'Horizontal', -60, 60)];
const STR = R('str', 'Strength', 0, 100, 1, PC), LEX = R('lexp', 'Exposure here', -2, 2, .05);
const ROW = Object.fromEntries([...SEC.flatMap(s => s.rows), ...GEO, STR, LEX].map(r => [r.k, r]));
const SECOF = Object.fromEntries([...SEC.flatMap(s => s.rows.map(r => [r.k, s.id])), ['rot', 'crop'], ['v', 'crop'], ['h', 'crop'], ['str', 'look'], ['lexp', 'masks']]);
const fmt = (r, v) => (r.a < 0 && v > 0 ? '+' : v < 0 ? '−' : '') + Math.abs(v).toFixed(r.s < .1 ? 2 : r.s < 1 ? 1 : 0) + r.u;
const fresh = () => ({ s: { ...ZERO }, hand: {}, loops: [], hist: [{ ic: 'file', t: 'Opened', w: 'As the camera saw it', s: { ...ZERO }, hand: {}, loops: [] }], at: 0, res: null, flag: false });
const photos = Array.from({ length: 24 }, (_, i) => ({ i, sc: i % 6, ver: 0, vers: [{ name: 'Original', ...fresh() }] }));
const V = p => p.vers[p.ver];
let cur = photos[0], tool = 'fine', sel = new Set([0]), holding = false, peek = null;

// One SVG filter per photo: a real tone curve and colour matrix, so sliders do what they say.
function filt(id, s) {
  let f = $('#f' + id); if (!f) { f = document.createElementNS('http://www.w3.org/2000/svg', 'filter'); f.id = 'f' + id; f.setAttribute('color-interpolation-filters', 'sRGB'); $('#defs').append(f); }
  const L = LOOKS[s.look] ?? {}, g = k => s[k] + (L[k] ?? 0) * s.str / 100;
  const t = g('temp') / 100, ti = g('tint') / 100, sa = clamp(1 + g('sat') / 100 + g('vib') / 220, 0, 3), wr = 1 + t * .32 + ti * .08, wg = 1 - ti * .14, wb = 1 - t * .32 + ti * .08;
  const m = [0, 1, 2].map(r => [.3, .59, .11].map((w, c) => ((w * (1 - sa) + (r === c ? sa : 0)) * [wr, wg, wb][c]).toFixed(4)).join(' ') + ' 0 0').join(' ');
  const T = []; for (let i = 0; i <= 24; i++) { let x = i / 24 * 2 ** g('exp'); x = x > .75 ? .75 + .25 * (1 - Math.exp(-(x - .75) * 3)) : x; x += g('sh') / 100 * .28 * x * (1 - x) ** 2 * 3; x += g('hi') / 100 * .25 * x * x * (1 - x) * 3; x = .45 + (x - .45) * (1 + g('con') / 160); const fd = g('fade') / 100 * .22; T.push(clamp(fd + x * (1 - fd * 1.3), 0, 1).toFixed(3)); }
  f.innerHTML = `<feColorMatrix values="${m} 0 0 0 1 0"/><feComponentTransfer>${['R', 'G', 'B'].map(c => `<feFunc${c} type="table" tableValues="${T.join(' ')}"/>`).join('')}</feComponentTransfer>`;
  return `url(#f${id})`;
}
const thumb = p => el('img', { src: small[p.sc].url, alt: '', draggable: false, style: `filter:${filt('t' + p.i, V(p).s)}` });

// ---------- geometry: turn and lean the photo behind a still frame
const box = { W: 900, H: 600, w: 900, h: 600 };
const mat = (s, k = 1) => new DOMMatrix(`scale(${k}) perspective(${box.W * .7}px) rotateX(${s.v * .6}deg) rotateY(${s.h * .6}deg) rotate(${s.rot}deg)`);
const fwd = (m, [x, y]) => { const w = m.m14 * x + m.m24 * y + m.m44; return [(m.m11 * x + m.m21 * y + m.m41) / w, (m.m12 * x + m.m22 * y + m.m42) / w]; };
function inv(m, [X, Y]) { // solves the plane mapping for one screen point
  const a = m.m11 - X * m.m14, b = m.m21 - X * m.m24, c = X * m.m44 - m.m41, d = m.m12 - Y * m.m14, e = m.m22 - Y * m.m24, f = Y * m.m44 - m.m42, D = a * e - b * d;
  return [(c * e - b * f) / D, (a * f - c * d) / D];
}
function fill(s) { for (let k = 1; k < 4; k += .01) { const m = mat(s, k); if ([[-1, -1], [1, -1], [1, 1], [-1, 1]].every(([a, b]) => { const q = inv(m, [a * box.w / 2, b * box.h / 2]); return Math.abs(q[0]) <= box.W / 2 + .5 && Math.abs(q[1]) <= box.H / 2 + .5; })) return k; } return 4; }
const off = (m, l) => { const [a, b] = l.map(q => fwd(m, q)), ang = Math.atan2(b[1] - a[1], b[0] - a[0]); return Math.sin(2 * ang) ** 2; };
function solve(lines, s, keys) { // smallest turn and lean that makes the drawn lines upright or level
  let best = { ...s }; for (const k of keys) best[k] = 0; const cost = q => { const m = mat(q); return lines.reduce((t, l) => t + off(m, l), 0) + (q.v ** 2 + q.h ** 2) * 1e-8; };
  let c = cost(best); for (let st = 8; st > .02; st /= 1.6) for (let n = 0; n < 40; n++) { let ok = false; for (const k of keys) for (const d of [-st, st]) { const q = { ...best, [k]: clamp(best[k] + d, ROW[k].a, ROW[k].b) }, e = cost(q); if (e < c) { best = q; c = e; ok = true; } } if (!ok) break; }
  for (const k of keys) best[k] = +best[k].toFixed(k === 'rot' ? 1 : 0); return best;
}
const walls = p => HX.map(x => [hp(p, x, 0), hp(p, x, 1)].map(q => rotP(q, p.tilt).map(n => n * box.W)));
const shore = p => [[-.4, .08], [.4, .08]].map(q => rotP(q, p.tilt).map(n => n * box.W));

// ---------- Edit: drawing
let zoom = 1, pan = [0, 0], mode = null, guides = [], lassoOp = 'add', newest = null;
let shownScene = -1;
function layout() {
  const st = $('#stage'), W = st.clientWidth - 48, H = st.clientHeight - 48; box.W = Math.min(W, H * 1.5); box.H = box.W / 1.5;
  const [a, b] = V(cur).s.asp.split(':').map(Number), r = a / b; box.w = Math.min(box.W, box.H * r); box.h = box.w / r;
}
function paint() {
  layout(); const v = V(cur), s = peek ?? v.s, sc = SCENES[cur.sc];
  if (shownScene !== cur.sc) { shownScene = cur.sc; draw($('#cv'), sc, 1200); const l = $('#lc'); l.width = 1200; l.height = 800; l.getContext('2d').drawImage($('#cv'), 0, 0); }
  const fr = $('#fr'), ph = $('#ph'); fr.style.cssText = `width:${box.w}px;height:${box.h}px;transform:translate(${pan[0]}px,${pan[1]}px) scale(${zoom}) translate(-50%,-50%)`;
  ph.style.cssText = `width:${box.W}px;height:${box.H}px;margin:${-box.H / 2}px 0 0 ${-box.W / 2}px;transform:${mat(s, fill(s))}`;
  $('#grid').style.cssText = `width:${box.w}px;height:${box.h}px;left:calc(50% - ${box.w / 2}px);top:calc(50% - ${box.h / 2}px)`;
  const bef = holding; $('#cv').style.filter = bef ? 'none' : filt('m', s);
  $('#nz').style.opacity = bef ? sc.noise / 60 : sc.noise / 60 * (1 - s.noise / 100); $('#vg').style.opacity = bef ? 0 : s.vig / 130;
  const has = v.loops.length && !bef; $('#lc').style.display = has ? '' : 'none'; if (has) $('#lc').style.filter = filt('l', { ...s, exp: s.exp + s.lexp });
  $('#btag').hidden = !bef; $('#before').setAttribute('aria-pressed', bef); $('#zoom').textContent = zoom > 1 ? '100%' : 'Fit';
  $('#ew').classList.toggle('cropping', tool === 'crop');
  drawMask(); const t = $(`#frow [data-i="${cur.i}"] img`); if (t) t.style.filter = filt('t' + cur.i, v.s); const q = $(`#lgrid [data-i="${cur.i}"] img`); if (q) q.style.filter = `url(#ft${cur.i})`;
}
const toSrc = (x, y) => { const r = $('#stage').getBoundingClientRect(), s = V(cur).s; const X = (x - r.left - r.width / 2 - pan[0]) / zoom, Y = (y - r.top - r.height / 2 - pan[1]) / zoom; return inv(mat(s, fill(s)), [X, Y]); };
const toScr = q => { const st = $('#stage'), s = V(cur).s, [x, y] = fwd(mat(s, fill(s)), q); return [x * zoom + pan[0] + st.clientWidth / 2, y * zoom + pan[1] + st.clientHeight / 2]; };
function drawMask() {
  const v = V(cur), mk = $('#mk'), W = box.W, H = box.H; mk.setAttribute('viewBox', `${-W / 2} ${-H / 2} ${W} ${H}`);
  mk.innerHTML = tool === 'masks' && !holding ? v.loops.map(l => `<path d="M${l.pts.map(q => q.map(n => (n * W).toFixed(1)).join(' ')).join('L')}Z" fill="${v.s.lexp ? 'none' : l.op === 'add' ? '#ff4d6a33' : '#0006'}" stroke="#fff" stroke-width="1.5" stroke-dasharray="5 4"/>`).join('') : '';
  const c = document.createElement('canvas'); c.width = 600; c.height = 400; const g = c.getContext('2d'); g.translate(300, 200); g.scale(600, 600);
  for (const l of v.loops) { g.globalCompositeOperation = l.op === 'add' ? 'source-over' : 'destination-out'; g.beginPath(); l.pts.forEach(q => g.lineTo(...q)); g.fill(); }
  if (v.loops.length) $('#lc').style.maskImage = $('#lc').style.webkitMaskImage = `url(${c.toDataURL()})`, $('#lc').style.maskSize = '100% 100%';
}
{ const n = $('#nz'); n.width = 600; n.height = 400; const g = n.getContext('2d'), im = g.createImageData(600, 400); for (let i = 0; i < im.data.length; i += 4) { const x = Math.random() * 255; im.data[i] = x; im.data[i + 1] = Math.random() * 255; im.data[i + 2] = Math.random() * 255; im.data[i + 3] = 255; } g.putImageData(im, 0, 0); }

// ---------- history
const snap = v => ({ s: { ...v.s }, hand: { ...v.hand }, loops: [...v.loops] });
function commit(p, ic, t, w, key) {
  const v = V(p); v.hist.length = v.at + 1; const last = v.hist[v.at]; const row = { ic, t, w, key, at: new Date(), ...snap(v) };
  if (key && last.key === key) { row.from = last.from; if (row.from !== undefined) row.t = `${ROW[key].n} ${fmt(ROW[key], row.from)} to ${fmt(ROW[key], v.s[key])}`; v.hist[v.at] = row; } else { if (key) row.from = last.s[key]; v.hist.push(row); v.at++; }
}
function goTo(n) { const v = V(cur); if (!v.hist[n]) return; v.at = n; const h = v.hist[n]; v.s = { ...h.s }; v.hand = { ...h.hand }; v.loops = [...h.loops]; v.res = null; peek = null; refresh(); }
function setBy(p, k, val) { const v = V(p), from = v.s[k]; if (val === from) return; v.s[k] = val; if (val === ZERO[k]) delete v.hand[k]; else v.hand[k] = 1; const h = v.hist[v.at], f = h.key === k ? h.from : h.s[k]; commit(p, SECOF[k] in ICON ? SECOF[k] : 'fine', `${ROW[k].n} ${fmt(ROW[k], f)} to ${fmt(ROW[k], val)}`, 'By hand', k); }

// ---------- Auto, in three sizes
const PARTS = {
  light: { n: 'Light', keys: ['exp', 'hi', 'sh'], run: m => { let e = clamp(Math.log2(122 / m.l) * .8, -1.5, 1.5); e = Math.abs(e) < .12 ? 0 : Math.round(e * 20) / 20; return { exp: e, hi: m.hot > .02 ? -Math.round(clamp(m.hot * 160, 10, 60)) : 0, sh: m.l < 80 ? Math.round((80 - m.l) * .5) : 0 }; }, say: s => s.exp || s.hi || s.sh ? `Light ${fmt(ROW.exp, s.exp)}` : 'Light: fine as it is' },
  wb: { n: 'White balance', keys: ['temp', 'tint'], run: m => ({ temp: Math.abs(m.rb) < .06 ? 0 : clamp(Math.round(-m.rb * 105), -60, 60), tint: 0 }), say: s => s.temp ? `White balance ${s.temp > 0 ? 'warmer' : 'cooler'}, ${fmt(ROW.temp, s.temp)}` : 'White balance: fine as it is' },
  detail: { n: 'Detail', keys: ['noise'], run: m => ({ noise: m.noise < 8 ? 0 : Math.min(80, Math.round(m.noise * 1.5)) }), say: s => s.noise ? `Noise reduction ${s.noise}` : 'Noise: nothing to do' },
  rot: { n: 'Straighten', keys: ['rot'], run: (m, s) => m.fog ? null : ({ rot: solve([shore(SCENES[m.i])], { ...s, v: s.v, h: s.h }, ['rot']).rot }), say: s => s.rot ? `Straighten ${fmt(ROW.rot, s.rot)}` : 'Straighten: already level' },
};
MEASURE.forEach((m, i) => m.i = i);
function auto(p, which, label) { // replaces values set by hand; the badge on the button says so first
  const v = V(p), m = MEASURE[p.sc], was = snap(v), res = [];
  for (const id of which) {
    const P = PARTS[id], got = P.run(m, v.s); if (!got) { res.push({ t: `${P.n}: not sure, left alone` }); continue; }
    const prev = {}, hand = {};
    for (const k of P.keys) { prev[k] = v.s[k]; if (v.hand[k]) hand[k] = 1; v.s[k] = got[k]; delete v.hand[k]; }
    res.push({ n: P.n, t: P.say(v.s), hand, prev: P.keys.some(k => prev[k] !== v.s[k]) ? prev : null });
  }
  if (JSON.stringify(v.s) === JSON.stringify(was.s)) { v.res ??= res; return false; } // pressing twice changes nothing
  v.res = res; commit(p, 'auto', label, res.filter(r => r.prev).map(r => r.t).join(', ')); return true;
}
const mine = (p, which) => which.flatMap(id => { const v = V(p), got = PARTS[id].run(MEASURE[p.sc], v.s); return got ? PARTS[id].keys.filter(k => v.hand[k] && got[k] !== v.s[k]) : []; });
const list = a => a.length < 2 ? a.join('') : `${a.slice(0, -1).join(', ')} and ${a.at(-1)}`;
function warn(b, L, which, plain) {
  const per = L.map(p => mine(p, which)).filter(k => k.length), names = [...new Set(per.flat())].map(k => ROW[k].n);
  const t = !per.length ? '' : L.length > 1 ? `You edited ${per.length} of these ${L.length} photos by hand. Auto will replace ${list(names)} there. Undo brings them back.` : `You set ${list(names)} by hand. Auto will replace ${names.length > 1 ? 'them' : 'it'}. Undo brings ${names.length > 1 ? 'them' : 'it'} back.`;
  $('.warn', b)?.remove(); if (t) b.append(el('span', { className: 'warn', textContent: '!', ariaHidden: 'true' }));
  b.dataset.tip = t || plain; b.setAttribute('aria-description', t || plain); return b;
}
{ const tip = el('div', { className: 'tip', hidden: true }); tip.setAttribute('role', 'tooltip'); document.body.append(tip); let on = null;
  let wait, gone = -1e9; const off = () => { clearTimeout(wait); if (on && !tip.hidden) gone = performance.now(); on = null; tip.hidden = true; };
  const show = (e, now) => { const b = e.target.closest?.('[data-tip]') ?? null; if (b === on) return; off(); on = b; if (!b) return; wait = setTimeout(() => { if (!b.isConnected) return off(); tip.hidden = false; tip.textContent = b.dataset.tip; const q = b.getBoundingClientRect(); tip.style.left = clamp(q.right - tip.offsetWidth, 8, innerWidth - tip.offsetWidth - 8) + 'px'; tip.style.top = q.bottom + 6 + 'px'; }, now || performance.now() - gone < 400 ? 0 : 500); };
  document.addEventListener('pointerover', e => show(e)); document.addEventListener('focusin', e => { off(); if (e.target.matches(':focus-visible')) show(e, true); }); for (const n of ['pointerdown', 'focusout']) document.addEventListener(n, off); addEventListener('scroll', off, true); addEventListener('keydown', e => e.key === 'Escape' && off()); }
const ALL = ['light', 'wb', 'detail', 'rot'], FINE = ['light', 'wb', 'detail'];
function results() {
  warn($('#auto'), [cur], ALL, 'Light, white balance, noise and straighten (A)'); $$('#panel button').forEach(b => b.which && warn(b, [cur], b.which, b.ariaLabel));
  const v = V(cur), b = $('#res'); b.replaceChildren(); if (!v.res) return;
  for (const r of v.res) {
    if (!r.prev) { b.append(el('p', { textContent: r.t })); continue; }
    const x = el('button', { title: 'Take back only this part' }, r.t, el('span', { textContent: 'Take back' }));
    x.onclick = () => { const n = v.res.indexOf(r); Object.assign(v.s, r.prev); Object.assign(v.hand, r.hand); r.prev = null; r.t = `${r.n}: taken back`; commit(cur, 'undo', r.t, 'The other parts stay'); refresh(); ($$('#res > *')[n + 1] ?? $('#auto')).focus?.(); }; b.append(x);
  }
}

// ---------- panel rows
function row(r, get, set, done) {
  const box = el('div', { className: 'row' }), num = el('input', { className: 'num', type: 'text' }), rg = el('input', { type: 'range', min: r.a, max: r.b, step: r.s }), rs = el('button', { className: 'rs', innerHTML: icon('reset'), title: `Reset ${r.n}` });
  rs.setAttribute('aria-label', `Reset ${r.n}`); num.setAttribute('aria-label', `${r.n}, number`); rg.setAttribute('aria-label', r.n);
  const name = el('span', { textContent: r.n }), show = () => { const v = get(); rg.value = v; if (document.activeElement !== num) num.value = fmt(r, v); box.classList.toggle('ch', v !== ZERO[r.k]); };
  rg.oninput = () => { set(+rg.value, false); show(); }; rg.onchange = () => { set(+rg.value, true); show(); done?.(); };
  const back = () => { set(ZERO[r.k], true); show(); done?.(); rg.focus({ preventScroll: true }); }; rs.onclick = back; name.ondblclick = rg.ondblclick = back;
  num.onchange = () => { const v = parseFloat(num.value.replace('−', '-').replace(',', '.')); if (!isNaN(v)) set(clamp(v, r.a, r.b), true); num.blur(); show(); done?.(); };
  num.onfocus = () => num.select(); num.onkeydown = e => { if (e.key === 'ArrowUp' || e.key === 'ArrowDown') { e.preventDefault(); set(+clamp(get() + (e.key === 'ArrowUp' ? r.s : -r.s), r.a, r.b).toFixed(2), true); num.value = fmt(r, get()); rg.value = get(); box.classList.toggle('ch', get() !== ZERO[r.k]); } };
  box.append(el('div', {}, name, rs, num), rg); box.show = show; show(); return box;
}
const live = [];
const erow = r => { const x = row(r, () => V(cur).s[r.k], (val, end) => { const v = V(cur); if (end) { const base = v.hist[v.at].s[r.k]; v.s[r.k] = base; setBy(cur, r.k, val); v.s[r.k] = val; chrome(); } else v.s[r.k] = val; paint(); if (GEO.includes(r)) $('#grid').classList.toggle('on', !end); }); live.push(x); return x; };
const head = (t, ic, ...k) => { const h = el('div', { className: 'ph' }, t, ...k); return h; };
const autoB = (label, which) => { const b = el('button', { textContent: 'Auto' }); b.setAttribute('aria-label', label); b.which = which; warn(b, [cur], which, label); b.onclick = () => { auto(cur, which, label); refresh(); $(`#panel [aria-label="${label}"]`)?.focus({ preventScroll: true }); }; return b; };

const PANEL = {
  fine: ['Fine-tune', b => {
    b.append(head('Fine-tune', '', autoB('Auto for all of Fine-tune', FINE)));
    for (const s of SEC) { const h = el('h4', { innerHTML: icon(s.id) + s.n }); if (s.auto) h.append(autoB(`Auto ${s.n}`, [s.id])); b.append(el('div', { className: 'sec' }, h, ...s.rows.map(erow))); }
  }],
  look: ['Look', b => {
    b.append(head('Look')); const pr = el('button', { className: 'wide', textContent: 'Which do you prefer?' }); pr.onclick = pair; b.append(pr, el('p', { className: 'note', textContent: 'Five quick choices on your own photo find a starting point.' }));
    const g = el('div', { className: 'looks' }); for (const n of ['', ...Object.keys(LOOKS)]) { const x = el('button', {}, el('img', { src: small[cur.sc].url, alt: '', style: `filter:${filt('k' + n.replace(' ', ''), { ...V(cur).s, look: n, str: 100 })}` }), n || 'No look'); x.setAttribute('aria-pressed', V(cur).s.look === n); x.onclick = () => { if (V(cur).s.look === n) return; V(cur).s.look = n; V(cur).hand.look = 1; commit(cur, 'look', `Look: ${n || 'none'}`, 'By hand'); refresh(); }; g.append(x); }
    const st = erow(STR); if (!V(cur).s.look) $$('input,button', st).forEach(x => x.disabled = true); b.append(el('div', { className: 'sec' }, st), g);
  }],
  crop: ['Crop', b => {
    b.append(head('Crop', '', autoB('Auto Straighten', ['rot'])));
    const as = el('div', { className: 'btns' }); for (const a of ['3:2', '4:3', '1:1', '16:9']) { const x = el('button', { textContent: a }); x.setAttribute('aria-pressed', V(cur).s.asp === a); x.onclick = () => { if (V(cur).s.asp === a) return; V(cur).s.asp = a; commit(cur, 'crop', `Shape ${a}`, 'By hand'); refresh(); }; as.append(x); }
    const t = el('div', { className: 'btns' }); const mk = (id, n, tip) => { const x = el('button', { textContent: n, title: tip }); x.setAttribute('aria-pressed', mode === id); x.onclick = () => { mode = mode === id ? null : id; guides = []; refresh(); }; return x; };
    const up = el('button', { textContent: 'Upright', title: 'Straightens leaning buildings' }); up.onclick = () => { if (SCENES[cur.sc].fog) return say('No clear lines found. Nothing was changed.'); const q = solve(walls(SCENES[cur.sc]), V(cur).s, ['rot', 'v']); geo(q, 'Upright', 'Lines found on their own'); };
    t.append(mk('line', 'Draw a line', 'Drag along something that should be level or upright'), mk('guided', 'Guided', 'Draw two to four lines along edges that should be straight'), up);
    b.append(as, el('div', { className: 'sec' }, el('h4', { textContent: 'Straighten' }), t, el('p', { className: 'note', textContent: 'Draw a line: along the shore. Guided: along both walls. In this sketch, Upright and Auto know where the lines are.' }), ...GEO.map(erow)));
  }],
  masks: ['Masks', b => {
    b.append(head('Masks')); const t = el('div', { className: 'btns' }); for (const [k, n] of [['add', 'Add'], ['sub', 'Subtract']]) { const x = el('button', { textContent: n }); x.setAttribute('aria-pressed', lassoOp === k); x.onclick = () => { lassoOp = k; refresh(); }; t.append(x); }
    const c = el('button', { textContent: 'Clear', disabled: !V(cur).loops.length }); c.onclick = () => { V(cur).loops = []; commit(cur, 'masks', 'Mask cleared', 'By hand'); refresh(); }; t.append(c);
    b.append(el('p', { className: 'note', textContent: 'Smart lasso: draw loosely around something and let go. Hold Option to keep the line as you drew it.' }), t);
    const r = erow(LEX); if (!V(cur).loops.length) $$('input,button', r).forEach(x => x.disabled = true); b.append(el('div', { className: 'sec' }, r), el('p', { className: 'note', textContent: 'In this sketch it knows three shapes: the house, the tree and the sun. How the app finds edges is an open question.' }));
  }],
  retouch: ['Retouch', b => b.append(head('Retouch'), el('p', { className: 'note', textContent: 'Stays as it is today. Not redrawn here.' }))],
  history: ['History', b => {
    const v = V(cur), rows = v.hist.map((h, n) => ({ h, n })).reverse(), one = ({ h, n }) => {
      const g = el('button', { className: 'go' + (n > v.at ? ' off' : ''), innerHTML: icon(h.ic) }), tx = el('span', {}, h.name ?? h.t, el('small', { textContent: [h.name && h.t, h.w].filter(Boolean).join(' · ') })); g.append(tx, el('small', { textContent: h.at ? h.at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : '' }));
      if (n === v.at) g.setAttribute('aria-current', 'step'); g.onmouseenter = () => { peek = h.s; paint(); }; g.onmouseleave = () => { peek = null; paint(); }; g.onclick = () => { goTo(n); $('.hist [aria-current]')?.focus({ preventScroll: true }); };
      const m = el('button', { className: 'ic', innerHTML: icon('mark'), title: h.pin ? 'Remove the bookmark' : 'Keep this step at the top' }); m.setAttribute('aria-label', m.title); m.setAttribute('aria-pressed', !!h.pin); m.onclick = () => { h.pin = !h.pin; refresh(); }; return el('li', {}, g, m);
    };
    b.append(head('History')); const pins = rows.filter(r => r.h.pin); if (pins.length) b.append(el('p', { className: 'note', textContent: 'Kept' }), el('ul', { className: 'hist' }, ...pins.map(one)), el('p', { className: 'note', textContent: 'All steps' })); b.append(el('ul', { className: 'hist' }, ...rows.map(one)));
  }],
  details: ['Details', b => {
    const n = cur.sc, x = [['f/8', 'Aperture'], [['1/250', '1/1000', '1/15', '1/125', '1/80', '1/500'][n], 'Shutter'], [['200', '100', '6400', '200', '800', '100'][n], 'ISO'], ['35', 'mm']];
    b.append(head('Details'), el('div', { className: 'expo' }, ...x.map(([a, t]) => el('div', {}, el('b', { textContent: a }), el('small', { textContent: t })))));
    const l = el('div', { className: 'info' }); for (const [ic, v, t] of [['camera', 'Example camera', 'Camera'], ['lens', '16-50 mm f/3.5-5.6', 'Lens'], ['date', '13 June 2026, 18:42', 'Taken'], ['place', 'No location in this file', 'Place'], ['file', `${NAMES(cur.i)} · 24.1 MB`, 'File']]) { const c = el('button', { innerHTML: icon(ic), title: 'Copy' }), s = el('small', { textContent: t }), sp = el('span', {}, v, s); c.append(sp); c.onclick = () => { navigator.clipboard?.writeText(v).catch(() => {}); s.textContent = `${t} · copied`; setTimeout(() => s.textContent = t, 1400); }; l.append(c); }
    b.append(l, el('details', {}, el('summary', { textContent: 'All details' }), el('p', { className: 'note', textContent: 'The full list with its search, as today.' })));
  }],
};
const TICON = { fine: 'fine', look: 'look', crop: 'crop', masks: 'masks', retouch: 'retouch', history: 'history', details: 'details' };
for (const k in PANEL) { const t = el('button', { innerHTML: icon(TICON[k]) }); t.append(PANEL[k][0]); t.dataset.t = k; t.setAttribute('role', 'tab'); t.onclick = () => { tool = k; mode = null; guides = []; if (k === 'crop') zoom = 1, pan = [0, 0]; refresh(true); }; $('#tools').append(t); }
$('#tools').onkeydown = e => { const d = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]; if (!d) return; e.preventDefault(); const a = $$('#tools button'), n = a[(a.indexOf(document.activeElement) + d + a.length) % a.length]; n.click(); n.focus(); };

function chrome() { // the parts around the photo that follow the edit
  const v = V(cur); $('#undo').disabled = v.at < 1; $('#redo').disabled = v.at >= v.hist.length - 1; $('#fname').textContent = NAMES(cur.i); $('#vername').textContent = v.name; $('#flag').setAttribute('aria-pressed', v.flag); $('#flag').dataset.tip = v.flag ? 'Remove the flag (P)' : 'Keep this photo (P)'; $('#flag').setAttribute('aria-label', $('#flag').dataset.tip);
  results(); $('#left').textContent = `${photos.filter(p => p.vers.some(x => x.at > 0)).length}/24`;
  $$('#frow button').forEach(b => { const i = +b.dataset.i; b.classList.toggle('cur', i === cur.i); b.setAttribute('aria-selected', sel.has(i)); let d = $('.dot', b); const on = photos[i].vers.some(x => x.at > 0); if (on && !d) b.append(el('span', { className: 'dot', title: 'Edited' })); else if (!on) d?.remove(); });
  const f = $('#fsel'); if (sel.size < 2) f.replaceChildren('24 photos. Cmd-click or Shift-click selects several.'); else { const a = el('button', { textContent: 'Apply these edits' }), b = el('button', { textContent: 'Auto' }); a.onclick = () => { const src = V(cur).s; sel.forEach(i => { if (i === cur.i) return; const p = photos[i]; for (const k in ZERO) if (!['rot', 'v', 'h', 'asp', 'lexp'].includes(k)) { V(p).s[k] = src[k]; if (V(cur).hand[k]) V(p).hand[k] = 1; else delete V(p).hand[k]; } commit(p, 'look', `Edits from ${NAMES(cur.i)}`, 'Crop and straighten left alone'); }); thumbs(); refresh(); say(`Applied to ${sel.size - 1} photos. Crop and straighten were left alone.`); }; b.onclick = () => { sel.forEach(i => auto(photos[i], ALL, 'Auto')); thumbs(); refresh(); say(`${sel.size} photos corrected, each on its own.`); }; warn(b, [...sel].map(i => photos[i]), ALL, 'Measures each photo and corrects it on its own'); f.replaceChildren(`${sel.size} selected`, a, b); }
}
function refresh(top) { const b = $('#panel'), y = b.scrollTop; live.length = 0; b.replaceChildren(); $$('#tools button').forEach(t => { const on = t.dataset.t === tool; t.setAttribute('aria-selected', on); t.tabIndex = on ? 0 : -1; }); PANEL[tool][1](b); b.scrollTop = top === true ? 0 : y; $('#hint').hidden = !(mode || tool === 'masks'); $('#hint').textContent = mode === 'line' ? 'Drag along something that should be level or upright' : mode === 'guided' ? `Draw along a straight edge · ${guides.length} of 2` : 'Draw loosely around something'; chrome(); paint(); drawGuides(); }
let sayT; function say(t) { const h = $('#hint'); h.textContent = t; h.hidden = false; clearTimeout(sayT); sayT = setTimeout(() => { h.hidden = !(mode || tool === 'masks'); }, 4000); }
function thumbs() { const f = $('#frow'); if (!f.children.length) for (const p of photos.slice(0, 14)) { const b = el('button', { title: NAMES(p.i) }, thumb(p)); b.dataset.i = p.i; b.dataset.n = p.i + 1; b.setAttribute('aria-label', NAMES(p.i)); b.setAttribute('role', 'option'); b.onclick = e => { if (e.metaKey || e.ctrlKey) sel.has(p.i) && sel.size > 1 ? sel.delete(p.i) : sel.add(p.i); else if (e.shiftKey) { const [a, z] = [cur.i, p.i].sort((x, y) => x - y); for (let i = a; i <= z; i++) sel.add(i); } else return open(p); chrome(); }; f.append(b); } else photos.forEach(p => filt('t' + p.i, V(p).s)); }
function open(p) { cur = p; sel = new Set([p.i]); zoom = 1; pan = [0, 0]; mode = null; guides = []; peek = null; refresh(); lib(); }

$('#auto').innerHTML = icon('auto') + 'Auto'; $('#auto').onclick = () => { auto(cur, ALL, 'Auto'); refresh(); };
$('#undo').innerHTML = icon('undo'); $('#undo').setAttribute('aria-label', 'Undo'); $('#undo').dataset.tip = 'Undo (⌘Z)'; $('#undo').onclick = () => goTo(V(cur).at - 1); $('#redo').innerHTML = icon('redo'); $('#redo').setAttribute('aria-label', 'Redo'); $('#redo').dataset.tip = 'Redo (⇧⌘Z)'; $('#redo').onclick = () => goTo(V(cur).at + 1);
$('#flag').innerHTML = icon('flag'); $('#flag').onclick = () => { V(cur).flag = !V(cur).flag; chrome(); }; $('#before').onclick = () => { holding = !holding; paint(); }; $('#zoom').onclick = () => { zoom = zoom > 1 ? 1 : 2; pan = [0, 0]; paint(); };
$('#verb').onclick = () => { const p = $('#verp'); if (!p.hidden) return shutV(); p.replaceChildren(...cur.vers.map((v, i) => { const b = el('button', { textContent: (i === cur.ver ? '✓ ' : '\u2003 ') + v.name }); b.onclick = () => { cur.ver = i; shutV(true); refresh(); }; return b; }));
  const n = el('button', { className: 'new' }, 'Try another version', el('small', { textContent: 'Keeps this edit and starts a copy.' })); n.onclick = () => { const v = V(cur), c = { ...fresh(), ...snap(v), name: `Version ${cur.vers.length + 1}` }; c.hist = [{ ic: 'file', t: 'Copied', w: `From ${v.name}`, ...snap(v) }]; cur.vers.push(c); cur.ver = cur.vers.length - 1; shutV(true); refresh(); }; p.append(n); p.hidden = false; $('#verb').setAttribute('aria-expanded', true); $('button', p).focus(); };
function shutV(f) { $('#verp').hidden = true; $('#verb').setAttribute('aria-expanded', false); if (f) $('#verb').focus(); }
document.addEventListener('pointerdown', e => { if (!e.target.closest('.menu')) shutV(); }); $('.menu').onkeydown = e => { if (e.key === 'Escape') { e.stopPropagation(); shutV(true); } };
$('#ew').addEventListener('keydown', e => { if (e.target.matches('.num') || !$('#pair').hidden && e.key !== 'Escape') return; const k = e.key.toLowerCase(); if ((e.metaKey || e.ctrlKey) && k === 'z') { e.preventDefault(); goTo(V(cur).at + (e.shiftKey ? 1 : -1)); } else if (e.metaKey || e.ctrlKey || e.repeat) return; else if (k === 'a') $('#auto').click(); else if (k === '\\') $('#before').click(); else if (k === 'p') $('#flag').click(); else if (k === 'escape') { if (!$('#pair').hidden) return endPair(); mode = null; guides = []; refresh(); } });

// ---------- on the photo: hold for Before, double-click to zoom, drag to move, lines and lasso
function geo(q, t, w) { const s = V(cur).s; if (['rot', 'v', 'h'].every(k => q[k] === s[k])) return say('Already straight.'); for (const k of ['rot', 'v', 'h']) { if (q[k] !== s[k]) V(cur).hand[k] = 1; s[k] = q[k]; } commit(cur, 'crop', `${t}: turned ${fmt(ROW.rot, s.rot)}${s.v || s.h ? `, leaned ${fmt(ROW.v, s.v || s.h)}` : ''}`, w); mode = null; guides = []; refresh(); say(`Turned ${fmt(ROW.rot, s.rot)}${s.v || s.h ? ' and stood upright' : ''}. Undo is in the top bar.`); }
let drag = null, holdT; const st = $('#stage'), seg = l => { const [a, b] = l; return `<path d="M${a}L${b}" stroke="#000" stroke-width="4" opacity=".5"/><path d="M${a}L${b}" stroke="#fff" stroke-width="2"/>${l.map(q => `<circle cx="${q[0]}" cy="${q[1]}" r="5" fill="none" stroke="#fff" stroke-width="2"/>`).join('')}`; };
function drawGuides(x = '') { $('#ov').innerHTML = guides.map(g => seg(g.map(toScr))).join('') + x; }
st.addEventListener('pointerdown', e => {
  if (e.button || e.target.closest('#pair') || drag) return; st.setPointerCapture(e.pointerId); const r = st.getBoundingClientRect(), p = [e.clientX - r.left, e.clientY - r.top];
  drag = { id: e.pointerId, p, q: p, c: [e.clientX, e.clientY], pan: [...pan], kind: mode ?? (tool === 'masks' ? 'lasso' : 'photo'), pts: [toSrc(e.clientX, e.clientY)], raw: [p], alt: e.altKey };
  if (drag.kind === 'photo') holdT = setTimeout(() => { drag.held = true; holding = true; paint(); }, 180);
});
st.addEventListener('pointermove', e => {
  if (!drag || e.pointerId !== drag.id) return; const r = st.getBoundingClientRect(); drag.q = [e.clientX - r.left, e.clientY - r.top]; const d = Math.hypot(drag.q[0] - drag.p[0], drag.q[1] - drag.p[1]);
  if (drag.kind === 'photo') { if (d > 4 && !drag.held) { clearTimeout(holdT); drag.moved = true; if (zoom > 1) { const lx = box.w * zoom / 2, ly = box.h * zoom / 2; pan = [clamp(drag.pan[0] + drag.q[0] - drag.p[0], -lx, lx), clamp(drag.pan[1] + drag.q[1] - drag.p[1], -ly, ly)]; paint(); } } }
  else if (drag.kind === 'lasso') { drag.pts.push(toSrc(e.clientX, e.clientY)); drag.raw.push(drag.q); $('#ov').innerHTML = `<path d="M${drag.raw.join('L')}" fill="#fff2" stroke="#fff" stroke-width="2"/>`; }
  else { const a = drag.p, b = drag.q; drawGuides(seg([a, b])); }
});
function endDrag(e, dropped) {
  if (!drag || e.pointerId !== drag.id) return; clearTimeout(holdT); const D = drag; drag = null; const long = Math.hypot(D.q[0] - D.p[0], D.q[1] - D.p[1]) > 24;
  if (D.kind === 'photo') { if (D.held) { holding = false; paint(); lastTap = 0; } else if (!D.moved && !dropped) { const now = performance.now(); if (now - lastTap < 350) { lastTap = 0; if (tool !== 'crop') $('#zoom').click(); } else lastTap = now; } return; }
  $('#ov').innerHTML = ''; if (dropped) return drawGuides();
  if (D.kind === 'lasso') { if (D.pts.length > 6) lasso(D.pts.map(q => q.map(n => n / box.W)), D.alt || e.altKey); return; }
  if (!long) { drawGuides(); return say('Drag a longer line.'); } const line = [D.pts[0], toSrc(e.clientX, e.clientY)];
  if (D.kind === 'line') geo(solve([line], V(cur).s, ['rot']), 'Line drawn', 'By hand'); else { guides.push(line); if (guides.length < 2) return refresh(); const up = guides.map(g => { const [a, b] = g; return Math.abs(b[1] - a[1]) > Math.abs(b[0] - a[0]); }); geo(solve(guides, V(cur).s, up[0] === up[1] ? ['rot', up[0] ? 'v' : 'h'] : ['rot', 'v', 'h']), 'Guided', 'Two lines drawn by hand'); }
}
let lastTap = 0; st.addEventListener('pointerup', e => endDrag(e)); st.addEventListener('pointercancel', e => endDrag(e, true));
const inside = ([x, y], P) => { let c = false; for (let i = 0, j = P.length - 1; i < P.length; j = i++) if (P[i][1] > y !== P[j][1] > y && x < (P[j][0] - P[i][0]) * (y - P[i][1]) / (P[j][1] - P[i][1]) + P[i][0]) c = !c; return c; };
function lasso(pts, plain) {
  let best = null, bs = .35; if (!plain) for (const [n, S] of Object.entries(shapes(SCENES[cur.sc]))) { let a = 0, b = 0, both = 0; for (let x = -.5; x < .5; x += .012) for (let y = -.33; y < .33; y += .012) { const i = inside([x, y], pts), j = inside([x, y], S); a += i; b += j; both += i && j; } const u = both / (a + b - both); if (u > bs) { bs = u; best = [n, S]; } }
  const v = V(cur), L = { op: lassoOp === 'add' ? 'add' : 'sub', pts, raw: pts }; v.loops = [...v.loops, L];
  const end = () => { commit(cur, 'masks', best ? `Mask: ${best[0].toLowerCase()}` : 'Mask: drawn by hand', lassoOp === 'add' ? 'Added' : 'Subtracted'); refresh(); say(best ? `Found the ${best[0].toLowerCase()}.` : plain ? 'Kept your line.' : 'No clear edge found. Kept your line.'); };
  if (!best) return end(); const S = best[1], edge = q => { let o, d = 9; S.forEach((a, i) => { const b = S[(i + 1) % S.length], dx = b[0] - a[0], dy = b[1] - a[1], t = clamp(((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / (dx * dx + dy * dy), 0, 1), r = [a[0] + dx * t, a[1] + dy * t], e = Math.hypot(r[0] - q[0], r[1] - q[1]); if (e < d) d = e, o = r; }); return o; };
  const to = pts.map(edge), t0 = performance.now(), who = cur; const step = now => { const k = still.matches ? 1 : clamp((now - t0) / 220, 0, 1), z = 1 - (1 - k) ** 3; L.pts = k < 1 ? pts.map((q, i) => [q[0] + (to[i][0] - q[0]) * z, q[1] + (to[i][1] - q[1]) * z]) : S; if (cur !== who) { L.pts = S; return; } drawMask(); k < 1 ? requestAnimationFrame(step) : end(); }; requestAnimationFrame(step);
}

// ---------- Which do you prefer?
const PAIRS = [['temp', -18, 18], ['con', -14, 16], ['exp', -.25, .25], ['sat', -16, 14], ['fade', 0, 22]]; let pairN = 0, pairS;
function pair() { pairN = 0; pairS = { ...V(cur).s }; $('#pair').hidden = false; showPair(); }
function showPair() {
  const [k, a, b] = PAIRS[pairN], P = $('#pair'), opt = (d, n) => { const s = { ...pairS, [k]: clamp(pairS[k] + d, ROW[k].a, ROW[k].b) }, x = el('button', { className: 'two' }, el('img', { src: small[cur.sc].url, alt: `Version ${n}`, style: `filter:${filt('p' + n, s)}` })); x.onclick = e => { if (e.detail > 1) return; pairS = s; ++pairN < PAIRS.length ? showPair() : endPair(); }; return x; };
  const sk = el('button', { className: 'end', textContent: 'Skip the rest' }); sk.onclick = endPair; P.replaceChildren(el('p', { textContent: `Which do you prefer?  ${pairN + 1} of ${PAIRS.length}` }), opt(a, 1), opt(b, 2), sk); $('.two', P).focus({ preventScroll: true });
}
function endPair() { $('#pair').hidden = true; const v = V(cur), ch = PAIRS.map(p => p[0]).filter(k => pairS[k] !== v.s[k]); if (ch.length) { ch.forEach(k => { v.s[k] = pairS[k]; v.hand[k] = 1; }); commit(cur, 'look', 'Your choices', ch.map(k => `${ROW[k].n} ${fmt(ROW[k], pairS[k])}`).join(', ')); } refresh(); say(ch.length ? 'Done. Every value is in Fine-tune, ready to change.' : 'Nothing was changed.'); $('#panel button').focus({ preventScroll: true }); }

// ---------- Library
const lg = $('#lgrid'); let anchor = 0;
for (const p of photos) { const c = el('button', { className: 'cell' }, thumb(p)); c.dataset.i = p.i; c.dataset.n = p.i + 1; c.setAttribute('role', 'option'); c.setAttribute('aria-label', NAMES(p.i));
  c.onclick = e => { if (e.metaKey || e.ctrlKey) sel.has(p.i) && sel.size > 1 ? sel.delete(p.i) : sel.add(p.i); else if (e.shiftKey) { const [a, z] = [anchor, p.i].sort((x, y) => x - y); sel = new Set(); for (let i = a; i <= z; i++) sel.add(i); } else { sel = new Set([p.i]); } if (!e.shiftKey) anchor = p.i; if (sel.size === 1) cur = photos[[...sel][0]]; else if (!sel.has(cur.i)) cur = photos[[...sel][0]]; lib(); refresh(); }; c.ondblclick = () => toEdit(p); lg.append(c); }
function toEdit(p) { open(p); $('#edit').scrollIntoView(); $('#ew').focus({ preventScroll: true }); }
lg.onkeydown = e => { const i = +document.activeElement.dataset?.i, cols = getComputedStyle(lg).gridTemplateColumns.split(' ').length, d = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols }[e.key]; if (d) { e.preventDefault(); const n = $(`[data-i="${clamp(i + d, 0, 23)}"]`, lg); n.focus(); n.click(); } else if (e.key === 'Enter' || e.key.toLowerCase() === 'e') { e.preventDefault(); toEdit(photos[i]); } };
let sz = 150; function size(n, x, y) { n = clamp(n, 96, 320); const r = lg.getBoundingClientRect(); x ??= r.left + r.width / 2; y ??= r.top + r.height / 2; const c = $$('.cell', lg).reduce((b, q) => { const k = q.getBoundingClientRect(), d = Math.hypot(k.left + k.width / 2 - x, k.top + k.height / 2 - y); return d < b.d ? { d, q, f: (y - k.top) / k.height } : b; }, { d: 1e9 }); sz = n; lg.style.setProperty('--sz', n + 'px'); $('#lsize').value = n; const k = c.q.getBoundingClientRect(); lg.scrollTop += k.top + k.height * c.f - y; }
$('#lsize').oninput = e => size(+e.target.value); lg.addEventListener('wheel', e => { if (!e.ctrlKey) return; e.preventDefault(); size(sz * Math.exp(-e.deltaY * .01), e.clientX, e.clientY); }, { passive: false });
const QUICK = ['exp', 'temp', 'con'];
function lib() {
  $$('.cell', lg).forEach(c => { const i = +c.dataset.i; c.setAttribute('aria-selected', sel.has(i)); c.tabIndex = i === cur.i ? 0 : -1; const on = photos[i].vers.some(x => x.at > 0), d = $('.dot', c); if (on && !d) c.append(el('span', { className: 'dot', title: 'Edited' })); else if (!on) d?.remove(); });
  const b = $('#qpanel'), many = sel.size > 1, L = [...sel].map(i => photos[i]); b.replaceChildren(head(many ? `${sel.size} photos` : NAMES(cur.i)));
  const a = el('button', { className: 'wide', innerHTML: icon('auto') + 'Auto' }); a.id = 'qauto'; warn(a, L, ALL, many ? 'Measures each photo and corrects it on its own' : 'Light, white balance, noise and straighten'); a.onclick = () => { const n = L.filter(p => auto(p, ALL, 'Auto')).length; L.forEach(p => filt('t' + p.i, V(p).s)); refresh(); lib(); note(n ? `Corrected ${n} ${n > 1 ? 'photos, each on its own' : 'photo'}.` : 'Nothing left to correct.', n); $('#qauto').focus(); };
  const lk = el('select', {}, ...['', ...Object.keys(LOOKS)].map(n => el('option', { value: n, textContent: n || 'No look' }))); lk.setAttribute('aria-label', 'Look'); lk.value = V(cur).s.look; lk.onchange = () => { L.forEach(p => { V(p).s.look = lk.value; V(p).hand.look = 1; commit(p, 'look', `Look: ${lk.value || 'none'}`, 'In Library'); filt('t' + p.i, V(p).s); }); refresh(); note(`Look set on ${L.length} ${many ? 'photos' : 'photo'}.`, L.length); };
  const sec = el('div', { className: 'sec' }, el('h4', { innerHTML: icon('fine') + (many ? 'Add to each photo' : 'Quick edit') }));
  for (const k of [...QUICK, ...(many ? [] : ['rot'])]) { const r = k === 'temp' ? { ...ROW[k], n: 'Warmth' } : ROW[k]; const base = L.map(p => V(p).s[k]); let add = 0;
    sec.append(row(r, () => many ? add : V(cur).s[k], (v, end) => { add = v; L.forEach((p, i) => { const s = V(p).s, to = +clamp(many ? base[i] + v : v, r.a, r.b).toFixed(2); s[k] = to; filt('t' + p.i, s); if (end) { s[k] = V(p).hist[V(p).at].s[k]; setBy(p, k, to); s[k] = to; } }); if (end) { refresh(); $$('.cell', lg).forEach(c => { if (sel.has(+c.dataset.i) && !$('.dot', c)) c.append(el('span', { className: 'dot' })); }); note(`${r.n} changed on ${L.length} ${many ? 'photos' : 'photo'}.`, L.length); } })); }
  b.append(a, el('div', { className: 'btns' }, icoLabel('look', 'Look'), lk), sec, el('p', { className: 'line', id: 'qnote' }), el('button', { className: 'wide', textContent: 'Open in Edit', onclick: () => toEdit(cur) })); $('#qnote').setAttribute('role', 'status');
}
const icoLabel = (i, t) => el('span', { innerHTML: icon(i) + ' ' + t, style: 'display:flex;gap:8px;align-items:center;flex:1;font-weight:600' });
function note(t, n) { const L = [...sel].map(i => photos[i]), q = $('#qnote'), u = el('button', { textContent: 'Undo' }); u.onclick = () => { L.forEach(p => { const v = V(p); if (v.at < 1) return; const h = v.hist[--v.at]; Object.assign(v, { s: { ...h.s }, hand: { ...h.hand }, loops: [...h.loops], res: null }); filt('t' + p.i, v.s); }); refresh(); lib(); $('#qnote').textContent = 'Taken back.'; }; q.replaceChildren(t + ' ', ...(n ? [u] : [])); warn($('#qauto'), L, ALL, 'Measures each photo and corrects it on its own'); }

const setv = { theme: 'light', learn: true, imp: 0, paired: false, name: '', panel: '', cloud: 0, have: [0, 1, 0] }; // what Settings holds

// ---------- Import: one clock, so changing the style half way keeps the work done
const DAYS = [['Friday 12 June', 48], ['Saturday 13 June', 131], ['Sunday 14 June', 62], ['Monday 15 June', 214], ['Tuesday 16 June', 297]], TOTAL = 752, SH = 560;
class Copy { // copying runs ahead, checking follows; now and then the card is slow
  constructor(root) { this.c = 0; this.k = 0; this.run = false; this.slow = 0; this.keep = new Set(); this.fast = 1; const b = $('.ctl', root); this.p = el('p'); this.go = el('button', { className: 'swap', innerHTML: '<span>Start</span><span>Stop</span><span>Go on</span><span>Again</span>' }); this.f = el('button', { textContent: 'Speed up' }); this.f.setAttribute('aria-pressed', false); this.f.onclick = () => { this.fast = this.fast > 1 ? 1 : 6; this.f.setAttribute('aria-pressed', this.fast > 1); };
    this.go.onclick = e => { if (e.detail > 1) return; if (this.k >= TOTAL) { this.c = this.k = 0; this.keep.clear(); this.run = follow = true; } else this.run = !this.run; this.text(); }; b.append(this.go, this.f, this.p); this.text(); }
  tick(dt) { if (!this.run) return; dt *= this.fast; this.slow -= dt; if (this.slow < -2.6) this.slow = .5 + Math.random() * .7; const go = this.slow > 0 ? 0 : 1; this.c = Math.min(TOTAL, this.c + dt * 9 * go); this.k = Math.min(this.c >= TOTAL ? TOTAL : Math.max(this.k, this.c - 14), this.k + dt * 8); if (this.k >= TOTAL) this.run = false; this.text(); }
  state(i) { return i < Math.floor(this.k) ? 2 : i < Math.floor(this.c) ? 1 : 0; }
  text() { const c = Math.floor(this.c), k = Math.floor(this.k), n = this.keep.size, i = k >= TOTAL ? 3 : this.run ? 1 : c ? 2 : 0; $$('span', this.go).forEach((s, j) => s.classList.toggle('on', i === j)); const t = (k >= TOTAL ? `All ${TOTAL} photos are copied and checked. You can take the card out.` : !c ? `${TOTAL} photos on the card, from ${DAYS.length} days.` : `Copied ${c} of ${TOTAL}, checked ${k}.${this.run ? this.slow > 0 ? ' Waiting for the card.' : '' : ' Stopped. What is copied is kept.'}`) + (n ? ` ${n} kept.` : ''); if (t !== this.last) tickLine(this.p, this.last = t, k >= TOTAL); }
}
const at = d => DAYS.slice(0, d).reduce((s, x) => s + x[1], 0), dayOf = i => DAYS.findIndex((_, d) => i < at(d + 1));
const frameState = ['w', 'c', ''], minis = small.map(c => { const m = document.createElement('canvas'); m.width = 144; m.height = 96; m.getContext('2d').drawImage(c, 0, 0, 144, 96); return m; });
const fmDiv = (sim, i) => el('span', { className: 'fm ' + frameState[sim.state(i)], style: `background-image:url(${small[i * 7 % 6].url})` });
const sim = new Copy($('#iw')), A = sim, B = sim, RA = $('[data-imp=place]'), RB = $('[data-imp=thing]');
// The canvas stays put while the browser scrolls a long, empty box behind it, so trackpad, keys and scroll bar all work as usual.
let follow = true;
const rail = (root, W, xOf) => { const R = { box: $('.rail', root), cv: $('canvas', root), W, xOf, VW: 1200, k: 1, pos: 0, set: 0 }; R.g = R.cv.getContext('2d');
  R.cam = () => R.box.scrollLeft / R.k; R.go = x => { R.pos = clamp(x * R.k, 0, R.W * R.k - R.box.clientWidth); R.box.scrollLeft = R.pos; R.set = R.box.scrollLeft; };
  R.fit = () => { const w = R.box.clientWidth; if (!w) return; const x = R.cam(); R.VW = clamp(Math.round(w / .85), 400, 1200); R.k = w / R.VW; const D = Math.min(2, devicePixelRatio || 1); R.cv.width = R.VW * D; R.cv.height = SH * D; R.g.setTransform(D, 0, 0, D, 0, 0); R.cv.style.width = w + 'px'; R.cv.style.height = SH * R.k + 'px'; $('.long', R.box).style.width = R.W * R.k + 'px'; R.go(x); };
  R.want = () => R.xOf(Math.min(TOTAL - 1, Math.floor(sim.c))) - R.VW * .6;
  R.track = dt => { if (!follow || !sim.run || heldS >= 0) return; // the rail waits while a strip is lit
    const to = clamp(R.want(), 0, R.W - R.VW) * R.k; if (still.matches) { if (Math.abs(to - R.pos) > R.VW * R.k * .3) R.go(to / R.k); } else R.go((R.pos + (to - R.pos) * Math.min(1, dt * 2.5)) / R.k); };
  R.box.addEventListener('scroll', () => { if (Math.abs(R.box.scrollLeft - R.set) > 2) { follow = false; R.pos = R.set = R.box.scrollLeft; } });
  new ResizeObserver(R.fit).observe(R.box); return R; };
// A day's name stays in view for as long as any of that day does.
const label = (R, x0, x1, w) => clamp(R.cam() + 16, x0, Math.max(x0, x1 - w));

// A. the drying cupboard
const ca = $('canvas', RA), PER = 8, FW = 88; const strips = []; DAYS.forEach(([, n], d) => { for (let s = 0; s < n; s += PER) strips.push({ d, from: at(d) + s, n: Math.min(PER, n - s) }); });
{ let x = 90; strips.forEach((s, i) => { if (i && strips[i - 1].d !== s.d) x += 48; s.x = x; x += 112; s.a = 0; s.w = 0; s.tw = Math.random() * 6; s.tv = 0; }); }
const ra = rail(RA, strips.at(-1).x + 90, i => strips.findLast(s => s.from <= i).x);
let ax = null, heldS = -1; ca.onpointermove = e => { const r = ca.getBoundingClientRect(), k = ra.VW / r.width, x = (e.clientX - r.left) * k + ra.cam(), y = (e.clientY - r.top) * k; if (ax !== null) for (const s of strips) if ((ax - s.x) * (x - s.x) <= 0 && x !== ax && y > 50) { s.w += clamp((x - ax) * .025, -1.4, 1.4) * (.4 + y / SH); s.tv += (x - ax) * .05; } ax = x; }; ca.onpointerleave = () => ax = null;
ca.onclick = e => { const r = ca.getBoundingClientRect(), x = (e.clientX - r.left) * ra.VW / r.width + ra.cam(); const i = strips.findIndex(s => Math.abs(s.x - x) < 52); hold(i === heldS ? -1 : i); };
const heldB = el('button', { textContent: 'Light the next strip' }); heldB.onclick = () => { const i = heldS >= 0 ? heldS + 1 : strips.findIndex(s => s.x > ra.cam() + 40); hold(i >= strips.length ? -1 : i); if (heldS >= 0 && (strips[i].x < ra.cam() + 50 || strips[i].x > ra.cam() + ra.VW - 50)) { follow = false; ra.go(strips[i].x - 90); } }; $('.ctl', $('#iw')).append(heldB);
function hold(i) { heldS = i; const h = $('.held', RA); h.hidden = i < 0; if (i < 0) return; const s = strips[i]; h.style.left = ra.VW < 1000 ? '' : (s.x - ra.cam()) / ra.VW < .5 ? '70%' : '30%'; h.replaceChildren(`${DAYS[s.d][0]}, photos ${s.from - at(s.d) + 1} to ${s.from - at(s.d) + s.n}`, el('div', { className: 'lamp' }, ...Array.from({ length: s.n }, (_, j) => { const f = el('span', { className: 'ff', style: `--d:${.25 + j % 4 * .2}s` }, fmDiv(A, s.from + j)); f.dataset.n = s.from - at(s.d) + j + 1; return f; }))); h.key = ''; }
let ta = 0, dark = 0; function drawA(dt) {
  ta += dt; const g = ra.g, W = ra.VW, cam = ra.cam(); const bg = g.createRadialGradient(W * .82, 40, 30, W * .63, 200, 1000); bg.addColorStop(0, '#e9b878'); bg.addColorStop(.35, '#a06a3a'); bg.addColorStop(1, '#2d1a10'); g.fillStyle = bg; g.fillRect(0, 0, W, SH);
  g.save(); g.translate(-cam, 0); g.fillStyle = '#0003'; for (let x = Math.floor(cam / 150) * 150; x < cam + W; x += 150) g.fillRect(x, 0, 2, SH); g.fillStyle = '#20120a'; g.fillRect(cam, 34, W, 7); g.fillStyle = '#ffe0b055'; g.fillRect(cam, 34, W, 1.5);
  const air = A.run && !still.matches ? 1 : 0, fh = 51, top = 44;
  // A click puts a light behind that strip: the room goes dark first, so the light is what you see.
  dark = still.matches ? +(heldS >= 0) : dark + ((heldS >= 0) - dark) * Math.min(1, dt * 7);
  if (dark > .01) { g.fillStyle = `rgba(12,6,2,${.72 * dark})`; g.fillRect(cam, 0, W, SH); if (heldS >= 0) { const x = strips[heldS].x, y = top + strips[heldS].n * fh / 2, q = g.createRadialGradient(x, y, 20, x, y, 300); q.addColorStop(0, `rgba(255,246,226,${dark})`); q.addColorStop(.3, `rgba(255,226,170,${.75 * dark})`); q.addColorStop(1, 'rgba(255,200,120,0)'); g.fillStyle = q; g.fillRect(x - 300, 0, 600, SH); } }
  for (const s of strips) { if (s.x < cam - 260 || s.x > cam + W + 260) continue;
    if (!still.matches) for (let h = dt; h > 0; h -= .008) { const q = Math.min(h, .008); s.w += (-s.a * 9 - s.w * .55 + air * .22 * Math.sin(ta * 1.7 - s.x * .006) * (1 + Math.sin(ta * .37 + s.x))) * q; s.a = clamp(s.a + s.w * q, -.45, .45); s.tv += (-s.tv * .35 + air * .25 * Math.sin(ta * .6 + s.x)) * q; s.tw += s.tv * q; }
    const bend = y => s.a * y * (.55 + y / 900);
    for (const pass of [0, 1]) { if (!pass) { g.save(); g.translate(-16, 12); g.globalAlpha = .28; }
      for (let j = 0; j < s.n; j++) { const y = top + 10 + j * fh, x = s.x + bend(y - top), st = A.state(s.from + j); g.save(); g.transform(1, 0, (bend(y - top + fh) - bend(y - top)) / fh, 1, x - FW / 2, y); // leans with the strip, so the edge has no steps
        g.fillStyle = pass ? '#1a0f08' : '#000'; g.fillRect(0, 0, FW, fh + .5); if (pass) { g.fillStyle = '#e8b57a55'; for (let q = 0; q < 4; q++) { g.fillRect(2, 4 + q * 12.75, 4, 6); g.fillRect(FW - 6, 4 + q * 12.75, 4, 6); }
          if (st) { g.drawImage(minis[(s.from + j) * 7 % 6], 8, 1.5, 72, 48); if (st === 1) { g.fillStyle = '#e9e2d6cc'; g.fillRect(8, 1.5, 72, 48); } } } g.restore(); }
      if (pass) { const h = top + 10 + s.n * fh, x = s.x + bend(h - top), w = 8 + 26 * Math.abs(Math.cos(s.tw)); g.fillStyle = '#c9c4ba'; g.fillRect(s.x - 14, 34, 28, 18); g.fillStyle = '#8d8579'; g.fillRect(x - w, h, w * 2, 12); g.fillStyle = '#e5dfd2'; g.fillRect(x - w, h, w * 2, 2);
        const f = Math.floor(A.c) - s.from; if (A.run && f >= 0 && f < s.n) { const y = top + 10 + (A.c - s.from) * fh; g.fillStyle = '#eaf6ff'; g.beginPath(); g.ellipse(s.x + bend(y - top) + 30, y, 4.5, 6.5, 0, 0, 7); g.fill(); } } else g.restore(); }
  }
  g.textAlign = 'left'; DAYS.forEach(([n, c], d) => { const S = strips.filter(s => s.d === d), x0 = S[0].x - 44, x1 = S.at(-1).x + 44, x = label(ra, x0, x1, 196), k = clamp(Math.floor(A.k) - at(d), 0, c); g.fillStyle = '#1a0f08e0'; g.fillRect(x0, 500, Math.max(196, x1 - x0), 48); g.fillStyle = '#ffe9cf'; g.font = '600 20px system-ui'; g.fillText(n, x + 8, 520); g.font = '16px system-ui'; g.fillText(k >= c ? `All ${k} checked` : `${k} of ${c} checked`, x + 8, 540); }); g.restore();
  if (heldS >= 0) { const s = strips[heldS], h = $('.held', RA), key = Array.from({ length: s.n }, (_, j) => A.state(s.from + j)).join(''); if (key !== h.key) { $$('.fm', h).forEach((f, j) => f.className = 'fm ' + frameState[+key[j]]); h.key = key; } }
}

// B. the light table and its glass
const cb = $('canvas', RB), CW = 94, CH = 80, TOP = 40, sheetX = DAYS.map(() => []); let endB = 36; DAYS.forEach(([, n], d) => { for (let i = 0; i < n; i += 36) { sheetX[d].push(endB); endB += 6 * CW + 22; } endB += 34; });
const spot = i => { const d = dayOf(i), k = i - at(d); return [sheetX[d][Math.floor(k / 36)] + k % 6 * CW, TOP + Math.floor(k % 36 / 6) * CH]; }, SPOT = Array.from({ length: TOTAL }, (_, i) => spot(i));
const rb = rail(RB, endB - 34, i => SPOT[i][0]);
const glass = { x: 330, y: 200, vx: 0, vy: 0 }; let gd = null, moved = 0;
const posB = e => { const r = cb.getBoundingClientRect(), k = rb.VW / r.width; return [(e.clientX - r.left) * k, (e.clientY - r.top) * k]; };
cb.onpointerdown = e => { const [x, y] = posB(e); if (Math.hypot(x - glass.x, y - glass.y) > 110) { glass.vx = (x - glass.x) * 3.2; glass.vy = (y - glass.y) * 3.2; return; } gd = { x: x - glass.x, y: y - glass.y, t: performance.now() }; moved = 0; cb.setPointerCapture(e.pointerId); glass.vx = glass.vy = 0; };
cb.onpointermove = e => { if (!gd) return; const [x, y] = posB(e), now = performance.now(), dt = Math.max(8, now - gd.t) / 1000, nx = x - gd.x, ny = y - gd.y; moved += Math.hypot(nx - glass.x, ny - glass.y); glass.vx += ((nx - glass.x) / dt - glass.vx) * .4; glass.vy += ((ny - glass.y) / dt - glass.vy) * .4; glass.x = nx; glass.y = ny; gd.t = now; };
cb.onpointerup = e => { if (!gd) return; if (performance.now() - gd.t > 90 || still.matches) glass.vx = glass.vy = 0; if (moved < 5) keepAt(posB(e)); gd = null; }; cb.onpointercancel = () => gd = null;
const under = ([x, y]) => { x += rb.cam(); for (let i = 0; i < TOTAL; i++) { const [a, b] = SPOT[i]; if (x >= a && x < a + CW && y >= b && y < b + CH) return i; } return -1; }, ZB = 2;
function keepAt([x, y] = [glass.x, glass.y]) { const i = under([glass.x + (x - glass.x) / ZB, glass.y + (y - glass.y) / ZB]); if (i < 0) return; if (B.state(i) < 2) { B.p.textContent = B.last = 'This one is not checked yet.'; return; } B.keep.has(i) ? B.keep.delete(i) : B.keep.add(i); B.text(); }
cb.onkeydown = e => { const d = { ArrowLeft: [-CW, 0], ArrowRight: [CW, 0], ArrowUp: [0, -CH], ArrowDown: [0, CH] }[e.key]; if (d) { e.preventDefault(); glass.vx = glass.vy = 0; const x = glass.x + d[0], in_ = clamp(x, 100, rb.VW - 100); if (x !== in_) { follow = false; rb.go(rb.cam() + x - in_); } glass.x = in_; glass.y = clamp(glass.y + d[1], 40, SH - 40); } else if (e.key.toLowerCase() === 'k' && !e.repeat) keepAt(); };
function film(g) { const cam = rb.cam(); g.save(); g.translate(-cam, 0); g.fillStyle = '#1a1a1a'; g.font = '600 16px system-ui'; DAYS.forEach(([n, c], d) => { const k = clamp(Math.floor(B.k) - at(d), 0, c), t = `${n}   ${k >= c ? `all ${c} checked` : `${k} of ${c} checked`}`; g.fillText(t, label(rb, sheetX[d][0], sheetX[d].at(-1) + 6 * CW, 270), TOP - 12); });
  for (let i = 0; i < TOTAL; i++) { const [x, y] = SPOT[i], s = B.state(i); if (x < cam - CW || x > cam + rb.VW) continue; const w = CW - 6, h = 58, X = x + 3, Y = y + 8; g.fillStyle = '#20150f'; g.fillRect(x, y, CW + .5, CH - 6); g.fillStyle = '#fff9'; for (let k = 0; k < 7; k++) { g.fillRect(x + 4 + k * 13.4, y + 2, 6, 4); g.fillRect(x + 4 + k * 13.4, y + CH - 12, 6, 4); } if (!s) continue; g.drawImage(small[i * 7 % 6], X, Y, w, h); if (s === 1) { g.fillStyle = '#e9e5dcd0'; g.fillRect(X, Y, w, h); } if (B.keep.has(i)) { g.strokeStyle = '#ff3355'; g.lineWidth = 3; g.strokeRect(X + 1, Y + 1, w - 2, h - 2); } } g.restore(); }
function table(g) { g.fillStyle = '#eef3f4'; g.fillRect(0, 0, rb.VW, SH); for (let k = 0; k < 6; k++) { const y = 50 + k * 92, q = g.createLinearGradient(0, y - 40, 0, y + 40), c = k === 3 ? '255,214,214' : '255,255,250'; q.addColorStop(0, `rgba(${c},0)`); q.addColorStop(.5, `rgba(${c},1)`); q.addColorStop(1, `rgba(${c},0)`); g.fillStyle = q; g.fillRect(0, y - 40, rb.VW, 80); } }
function drawB(dt) {
  for (let h = dt; h > 0 && !gd; h -= .008) { const q = Math.min(h, .008), v = Math.hypot(glass.vx, glass.vy); if (v < 6) { glass.vx = glass.vy = 0; break; } const n = Math.max(0, v - (v * 1.5 + 420) * q) / v; glass.vx *= n; glass.vy *= n; glass.x += glass.vx * q; glass.y += glass.vy * q; if (glass.x < 40 || glass.x > rb.VW - 40) { glass.vx *= -.25; glass.x = clamp(glass.x, 40, rb.VW - 40); } if (glass.y < 40 || glass.y > SH - 40) { glass.vy *= -.25; glass.y = clamp(glass.y, 40, SH - 40); } }
  const g = rb.g; table(g); film(g); const { x, y } = glass, Rg = 100; g.save(); g.shadowColor = '#0008'; g.shadowBlur = 24; g.shadowOffsetY = 12; g.fillStyle = '#222'; g.beginPath(); g.arc(x, y, Rg + 9, 0, 7); g.fill(); g.restore();
  g.save(); g.beginPath(); g.arc(x, y, Rg, 0, 7); g.clip(); g.translate(x, y); g.scale(ZB, ZB); g.translate(-x, -y); table(g); film(g); g.restore();
  const sh = g.createRadialGradient(x - 30, y - 40, 10, x, y, Rg); sh.addColorStop(0, '#ffffff2e'); sh.addColorStop(.6, '#fff0'); sh.addColorStop(1, '#0005'); g.fillStyle = sh; g.beginPath(); g.arc(x, y, Rg, 0, 7); g.fill();
  if (document.activeElement === cb && cb.matches(':focus-visible')) { const i = under([x, y]); if (i >= 0) { g.fillStyle = '#ff3355'; g.beginPath(); g.arc(x, y, 3, 0, 7); g.fill(); } }
}

const seen = new Set(), first = new Set([RA, RB]), io = new IntersectionObserver(es => es.forEach(e => e.isIntersecting ? seen.add(e.target) : seen.delete(e.target))); io.observe(RA); io.observe(RB);
const jump = $('#days'), back = el('button', { textContent: 'Back to the copying' }); back.onclick = () => { follow = true; const R = RA.hidden ? rb : ra; if (still.matches || !sim.run) R.go(R.want()); }; $('.ctl', $('#iw')).append(back);
DAYS.forEach(([n], d) => { const b = el('button', {}, n, el('small')); b.onclick = () => { follow = false; ra.go(strips.find(s => s.d === d).x - 60); rb.go(sheetX[d][0] - 16); }; jump.append(b); });
function status() { back.style.visibility = !follow && sim.run ? 'visible' : 'hidden'; $$('small', jump).forEach((x, d) => { const c = DAYS[d][1], k = clamp(Math.floor(sim.k) - at(d), 0, c), t = k >= c ? `${c} checked` : `${k} of ${c}`; if (x.textContent !== t) x.textContent = t; }); }
function impStyle(v) { RA.hidden = v === 1; RB.hidden = v !== 1; const R = v === 1 ? rb : ra; R.fit(); if (follow && sim.c) R.go(R.want()); heldB.hidden = v === 1; $$('[name=imp],[name=simp]').forEach(r => r.checked = +r.value === v); setv.imp = v; }
let prev = performance.now(); requestAnimationFrame(function loop(now) { const dt = Math.min(.05, (now - prev) / 1000); prev = now; sim.tick(dt); status(); for (const [k, f, R] of [[RA, drawA, ra], [RB, drawB, rb]]) if (!k.hidden && (seen.has(k) || first.delete(k))) { R.track(dt); f(dt); } requestAnimationFrame(loop); });

// ---------- Back up: twins. Holding a curled one presses it flat, which is when it is copied again.
let bad; const BAD = { 5: 'changed on the drive', 17: 'missing on the drive', 26: 'could not be read' };
let tsee = null, tkeep = false, tfocus = 0; // the photo in the preview, whether a click keeps it, and the grid's one tab stop
const tbig = []; // the preview's larger pictures, drawn when first needed
function tpreview(i, keep = false) {
  const card = $('#tpv'); tsee = i; tkeep = i !== null && keep; card.classList.toggle('on', i !== null);
  [...$('#twins').children].forEach((b, k) => { b.classList.toggle('seen', k === i); b.setAttribute('aria-pressed', k === i && tkeep); });
  if (i === null) return card.replaceChildren(el('p', { className: 'note', textContent: 'Rest the pointer on a photo to see it here.' }));
  const s = i % 6; if (!tbig[s]) { const c = el('canvas'); draw(c, SCENES[s], 760); tbig[s] = c.toDataURL('image/jpeg', .88); }
  const kids = [el('img', { src: tbig[s], alt: `Photo DSC0${7101 + i}` }), el('b', { textContent: `DSC0${7101 + i}` }), el('small', { className: bad[i] ? 'bad' : '', textContent: bad[i] ? `The copy: ${bad[i]}` : 'Both copies match' })];
  if (bad[i]) { const x = el('button', { textContent: 'Copy it again' }); x.onclick = () => { delete bad[i]; twins(); $('#twins').children[i].focus(); }; kids.push(x); }
  if (tkeep) { const x = el('button', { className: 'x', textContent: '×', title: 'Close the preview' }); x.setAttribute('aria-label', 'Close the preview'); x.onclick = () => { tpreview(null); $('#twins').children[i].focus(); }; kids.push(x); }
  card.replaceChildren(...kids);
}
function twin(i) {
  const pic = () => el('i', {}, el('img', { src: small[i % 6].url, alt: '' })), b = el('button', { className: 'twin' }, el('span', {}, pic(), pic()), el('b', { textContent: 7101 + i }), el('small'));
  let t0 = 0, raf, copied = false;
  const stop = () => { cancelAnimationFrame(raf); if (bad[i]) b.style.setProperty('--p', 0); t0 = 0; };
  const run = () => { const p = Math.min(1, (performance.now() - t0) / 700); b.style.setProperty('--p', p); if (p < 1) raf = requestAnimationFrame(run); else { copied = true; delete bad[i]; twins(); tickLine($('small', b), 'Copied', true); } };
  const start = () => { if (!t0) copied = false; if (bad[i] && !t0) { t0 = performance.now(); run(); } };
  const click = () => { if (!copied) tkeep && tsee === i ? tpreview(null) : tpreview(i, true); copied = false; }; // a hold that copied is not also a click
  b.onpointerdown = e => { if (!e.button) start(); }; b.onpointerup = b.onpointerleave = b.onpointercancel = b.onblur = stop; b.onclick = click;
  const key = e => e.key === 'Enter' || e.key === ' ';
  b.onkeydown = e => { if (!key(e)) return; e.preventDefault(); if (!e.repeat) start(); };
  b.onkeyup = e => { stop(); if (key(e)) { e.preventDefault(); click(); } };
  b.onfocus = () => { $('#twins').children[tfocus].tabIndex = -1; b.tabIndex = 0; tfocus = i; };
  return b;
}
function twins(all) {
  if (all) bad = { ...BAD }; const w = $('#twins'); if (!w.children.length) for (let i = 0; i < 36; i++) w.append(twin(i));
  [...w.children].forEach((b, i) => { b.classList.toggle('bad', !!bad[i]); b.style.setProperty('--p', 0); $('small', b).textContent = bad[i] ?? '\u00a0'; b.setAttribute('aria-label', `DSC0${7101 + i}: ${bad[i] ? bad[i] + '. Hold to copy again' : 'both copies match'}`); b.tabIndex = i === tfocus ? 0 : -1; });
  const n = Object.keys(bad).length; tickLine($('#twl'), n ? `${36 - n} of 36 photos have a matching copy. ${n} ${n > 1 ? 'need' : 'needs'} copying again.` : 'All 36 photos have a matching copy on the drive.', !n);
  $('#twall').disabled = !n; $('#twall').textContent = n === 1 ? 'Copy it again' : n ? `Copy all ${n} again` : 'Nothing to copy'; tpreview(all ? null : tsee, tkeep);
}
{ // half a second opens the preview; from then on it follows the pointer until the pointer leaves the box
  let wait; const w = $('#twins'), at = e => { const b = e.target.closest?.('.twin'); return b ? [...w.children].indexOf(b) : -1; };
  w.addEventListener('pointerover', e => { const i = at(e); if (e.pointerType === 'touch' || tkeep || i === tsee) return; clearTimeout(wait); if (i < 0) return; if (tsee !== null) tpreview(i); else wait = setTimeout(() => tkeep || tpreview(i), 500); });
  w.addEventListener('pointerleave', () => clearTimeout(wait)); w.addEventListener('pointerdown', () => clearTimeout(wait));
  $('#bw').addEventListener('pointerleave', () => { clearTimeout(wait); if (!tkeep && tsee !== null) tpreview(null); });
  $('#bw').addEventListener('keydown', e => {
    if (e.key === 'Escape' && tsee !== null) { const i = tsee, inside = $('#tpv').contains(document.activeElement); tpreview(null); if (inside) w.children[i].focus(); return; }
    const i = at(e); if (i < 0) return; const top = w.children[0].offsetTop, cols = [...w.children].filter(b => b.offsetTop === top).length, step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols }[e.key];
    if (!step) return; e.preventDefault(); const b = w.children[i + step]; if (!b) return; b.focus(); if (tkeep) tpreview(i + step, true);
  });
}
$('#twall').onclick = () => { bad = {}; twins(); $('#twre').focus(); }; $('#twre').onclick = () => twins(true); twins(true);

// ---------- Export
const big = document.createElement('canvas'); draw(big, SCENES[5], 1500); let xn = 0, xt = 0, xurl, XN = 12;
const xpx = { .34: '2048 px', .68: '4096 px', 1: 'full size' }, xty = { JPEG: 'Small files that open everywhere.', TIFF: 'Large files that keep every detail for more editing.', PNG: 'Large files without loss, for screens and the web.' };
async function weigh() { const q = +$('#xq').value, z = +$('[name=xz]:checked').value, f = $('[name=xf]:checked').value, part = q < 70 ? 0 : q < 85 ? 1 : q < 95 ? 2 : 3;
  $('#xqo').textContent = q + '%'; $$('#xqn span').forEach((s, i) => s.classList.toggle('on', i === part)); $('#xq').setAttribute('aria-valuetext', `${q}%, ${$$('#xqn span')[part].textContent}`); $('#xqual').hidden = f !== 'JPEG'; $('#xfn').textContent = xty[f]; $('#xgn').textContent = $('#xg').checked ? 'Kept: the files say where each photo was taken' : 'Left out: nobody can see where you were';
  $('#xs').textContent = `${f}, ${xpx[z]}, ${$('#xg').checked ? 'with location' : 'no location'}, to ${$('#xd').value}`;
  const b = await new Promise(r => big.toBlob(r, 'image/jpeg', f === 'JPEG' ? q / 100 : 1)); if (q !== +$('#xq').value) return; URL.revokeObjectURL(xurl); $('#xp').src = xurl = URL.createObjectURL(b); const mb = f === 'JPEG' ? b.size / 1e6 * 16 * z * z : (f === 'TIFF' ? 144 : 90) * z * z, all = mb * XN; $('#xw').textContent = `About ${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB each, ${all > 1000 ? (all / 1000).toFixed(1) + ' GB' : Math.round(all) + ' MB'} for all ${XN} (example, from this drawing)`; }
// Export presets: a name for a set of choices. The three that come with the app cannot be removed; a changed one is offered as a new preset, never overwritten.
let XP = [{ n: 'Full size', q: 90, z: 1, g: false, f: 'JPEG', d: 'Pictures' }, { n: 'Messages', q: 80, z: .34, g: false, f: 'JPEG', d: 'Pictures/Messages' }, { n: 'Print', q: 100, z: 1, g: false, f: 'JPEG', d: 'Pictures/Print' }], xpn = 0;
const xset = () => ({ q: +$('#xq').value, z: +$('[name=xz]:checked').value, g: $('#xg').checked, f: $('[name=xf]:checked').value, d: $('#xd').value }), xsame = p => { const s = xset(); return Object.keys(s).every(k => s[k] === p[k]); };
function xpre() { const same = xsame(XP[xpn]); $('#xpre').replaceChildren(...XP.map((p, i) => { const b = el('button', { textContent: p.n + (i === xpn && !same ? ', changed' : ''), onclick: () => { xpn = i; $('#xq').value = p.q; $('#xg').checked = p.g; $('#xd').value = p.d; $$('[name=xz]').forEach(r => r.checked = +r.value === p.z); $$('[name=xf]').forEach(r => r.checked = r.value === p.f); xpre(); weigh(); $$('#xpre button')[i].focus(); } }); b.setAttribute('aria-pressed', i === xpn); b.disabled = !!xt; return b; })); $('#xsave').hidden = same || !!xt; $('#xdel').hidden = !XP[xpn].own; $('#xdel').textContent = `Remove the preset "${XP[xpn].n}"`; }
$('#xsave').onsubmit = e => { e.preventDefault(); const n = $('#xname').value.trim(), f = $('#xname'); f.setCustomValidity(!n ? 'Give it a name.' : XP.some(p => p.n.toLowerCase() === n.toLowerCase()) ? 'There is already a preset with this name.' : ''); if (!f.reportValidity()) return shake(f); XP.push({ n, ...xset(), own: 1 }); xpn = XP.length - 1; f.value = ''; xpre(); $$('#xpre button')[xpn].focus(); }; $('#xname').oninput = e => e.target.setCustomValidity('');
$('#xdel').onclick = () => { XP.splice(xpn, 1); xpn = 0; xpre(); $$('#xpre button')[0].click(); };
$$('#xq,#xg,#xd,[name=xz],[name=xf]').forEach(x => x.oninput = () => { xpre(); weigh(); }); xpre(); weigh();
// Two clocks. Saving (xst: wait, ok, bad) runs as fast as it can; the words count it. The tray keeps one fixed beat: everything saved in that time is shown together.
// In a long export it sleeps after XAWAKE ms: the tray only rocks, the line changes quietly. A failure or the pointer wakes it for a moment, the pointer for a shorter one each time; the end wakes it for good.
const XNEG = 600, XFADE = 700, XHOLD = 200, XBEAT = XNEG + XFADE + XHOLD, XAWAKE = 9000, XSHOW = 6, PEGS = 12, XNAP = [6000, 4500, 3000];
let xdir = 'Pictures', xst, xhung, xtry = 0, xtray = [], xbeat = 0, xwake = 0, xorder = [], xnaps = 0, xlast = 1, xt0 = 0, xn0 = 0, xsaid = -1, xquiet = 0; const xfails = () => XN > 12 ? [7, 499] : [7];
const xpic = i => (i + 1) % 6, xedit = i => { const k = xpic(i), m = MEASURE[k]; return filt('x' + k, { ...ZERO, ...PARTS.light.run(m), ...PARTS.wb.run(m), con: 12, vib: 25 }); };
const xneg = i => el('img', { className: 'neg', src: small[xpic(i)].url, alt: '' }), xpos = i => el('img', { className: 'pos', src: small[xpic(i)].url, alt: '', style: `filter:${xedit(i)}` });
$('#hang').append(...Array.from({ length: PEGS }, () => el('div', { className: 'peg' }, el('div', { className: 'print' }), el('small'))));
const xbadl = () => xst.flatMap((s, i) => s === 'bad' ? [i + 1] : []), xasleep = () => $('#room').classList.contains('sleep');
function xhang(ids, quiet) { // up to 12 photos each has its own peg; with more, the line shows the latest, in order, and a failed one keeps its peg
  const P = $$('#hang .peg'), slot = Array(PEGS).fill(-1); for (const i of ids) { xhung[i] = 1; xorder.push(i); }
  if (XN <= PEGS) ids.forEach(i => slot[i] = i);
  else { const on = P.map(q => q.dataset.i === undefined ? -1 : +q.dataset.i), B = xorder.filter(i => xst[i] === 'bad').slice(-4), ok = xorder.filter(i => xst[i] === 'ok').slice(B.length - PEGS).sort((x, y) => x - y);
    B.forEach(i => { let at = on.indexOf(i); if (at < 0) { at = Math.min(PEGS - 1, ok.filter(x => x < i).length); while (slot[at] >= 0 || (B.includes(on[at]) && on[at] !== i)) at = (at + PEGS - 1) % PEGS; } slot[at] = i; }); for (let k = 0; k < PEGS && ok.length; k++) if (slot[k] < 0) slot[k] = ok.shift(); }
  let d = 0; slot.forEach((i, k) => { const q = P[k]; if (i < 0 || (q.dataset.i === `${i}` && q.firstChild.dataset.s === xst[i])) return; q.dataset.i = i; const r = el('div', { className: `print${quiet || !ids.includes(i) ? ' still' : ''}` }, xst[i] === 'ok' ? xpos(i) : xneg(i)); r.dataset.s = xst[i]; if (xst[i] === 'bad') r.append(el('b', { textContent: 'Not saved' })); r.style.setProperty('--d', `${60 * d++}ms`); q.firstChild.replaceWith(r); q.lastChild.textContent = i + 1; });
}
function xlay(ids, more = 0) { xtray = ids; $('#sheet').className = `sheets${ids.length > 1 ? ' many' : ''}`; $('#sheet').replaceChildren(...ids.map(i => { const s = el('div', { className: 'sheet' }, xneg(i), xpos(i)); s.dataset.i = i; return s; }), ...(more > 0 ? [el('span', { className: 'more', textContent: `and ${more} more` })] : [])); }
const xnextup = () => { const o = []; for (let i = 0; i < XN && o.length < Math.min(XSHOW, xlast); i++) if (!xhung[i]) o.push(i); return o; };
function xwords() {
  let bad = xbadl(); xn = xst.filter(s => s === 'ok').length; const left = XN - xn - bad.length, k = xn === XN ? 4 : xt ? 1 : left === XN ? 0 : left ? 2 : 3;
  const why = !bad.length ? '' : bad.length === 1 ? ` Photo ${bad[0]} was not saved: its original file is missing.` : ` Photos ${list(bad.map(String))} were not saved: their original files are missing.`, d = xdir;
  tickLine($('#xl'), k === 4 ? `All ${XN} photos are in ${d}.` : k === 1 ? `${xn} of ${XN} saved.${why}` : k === 0 ? `${XN} photos are ready.` : k === 2 ? `Stopped. ${xn} saved, ${left} not yet.${why}` : `${xn} of ${XN} photos are in ${d}.${why}`, k === 4);
  const sec = xt && xn > xn0 ? (performance.now() - xt0) / (xn - xn0) * left / 1000 : 0; $('#xzz').textContent = xasleep() ? `Still working: ${xn} of ${XN} saved${sec > 60 ? `, about ${Math.round(sec / 60)} min left` : sec > 5 ? `, about ${Math.ceil(sec / 10) * 10} seconds left` : ''}` : '';
  if (k * 100 + bad.length !== xsaid) { xsaid = k * 100 + bad.length; $('#xsr').textContent = $('#xl').textContent; } return k; // read aloud only when something changes, not at every photo
}
function xshow() {
  const k = xwords(), bad = xbadl(); $('#room').classList.toggle('done', xst.every((s, i) => s === 'ok' && xhung[i])); $('#room').classList.toggle('work', !!xt || !!xbeat);
  $$('#xgo span')[0].textContent = `Export ${XN} photos`; $('#xtryt').textContent = bad.length > 1 ? `Try ${bad.length} again` : `Try photo ${bad[0] ?? 8} again`; $$('#xgo span').forEach((s, i) => s.classList.toggle('on', i === k));
  $$('#export details input, #xd, [name=xcount]').forEach(x => x.disabled = !!xt || (x.name === 'xcount' && !!xbeat)); if ($('#xpre').dataset.busy !== `${!!xt}`) { $('#xpre').dataset.busy = !!xt; xpre(); } $('#xdel').disabled = !!xt;
}
function xsleep(on) { if (xasleep() === on) return; $('#room').classList.toggle('sleep', on); if (on) xlay(xnextup().slice(0, 1)); xwords(); }
function xtick() { // once per beat, after the negatives have been seen
  const B = xst.flatMap((s, i) => s !== 'wait' && !xhung[i] ? [i] : []), more = xst.includes('wait'), end = () => { xbeat = 0; xsleep(false); xlay(xnextup().slice(0, more ? 1 : 0)); xshow(); };
  if (!B.length) { if (!xt) return end(); xbeat = setTimeout(xtick, 150); return; }
  if (B.some(i => xst[i] === 'bad')) xwake = Math.max(xwake, performance.now() + 2 * XBEAT);
  if (xt && XN > 12 && performance.now() > xwake) { xsleep(true); if (++xquiet % 3 === 0) xhang(B, true); xbeat = setTimeout(xtick, XBEAT); return; }
  xsleep(false); xlast = B.length; const show = [...B.filter(i => xst[i] === 'bad'), ...B.filter(i => xst[i] === 'ok')].slice(0, XSHOW).sort((a, b) => a - b); if (`${show}` !== `${xtray}` || B.length > XSHOW) xlay(show, B.length - show.length);
  requestAnimationFrame(() => requestAnimationFrame(() => $$('#sheet .sheet').forEach(s => s.classList.toggle('up', xst[s.dataset.i] === 'ok'))));
  xbeat = setTimeout(() => { xhang(B); if (!xst.includes('wait') && xhung.every(Boolean)) return end(); xlay(xnextup()); xbeat = setTimeout(xtick, XNEG); xshow(); }, XFADE + XHOLD); xshow();
}
function xsave() { const i = xst.indexOf('wait'); if (i < 0) { xt = 0; return xshow(); } xt = setTimeout(() => { xst[i] = xfails().includes(i) && !xtry ? 'bad' : 'ok'; xsave(); }, XN > 12 ? ($('#xfast').checked ? 4 : 50) : $('#xfast').checked ? 90 : 1500); xwords(); }
function xreset() { clearTimeout(xt); clearTimeout(xbeat); XN = +$('[name=xcount]:checked').value; xt = xtry = xbeat = xnaps = xn = xquiet = 0; xorder = []; xlast = 1; xst = Array(XN).fill('wait'); xhung = Array(XN).fill(0); $('#room').classList.remove('sleep'); $$('#hang .peg').forEach((p, i) => { delete p.dataset.i; p.firstChild.replaceWith(el('div', { className: 'print' })); p.lastChild.textContent = XN > 12 ? '\u00a0' : i + 1; }); xlay([0]); xshow(); weigh(); }
$('#xgo').onclick = e => { if (e.detail > 1 || xn === XN) return; if (xt) { clearTimeout(xt); xt = 0; return xshow(); }
  if (!xst.includes('wait')) { xtry = 1; xst = xst.map((s, i) => { if (s === 'bad') { xhung[i] = 0; xorder = xorder.filter(o => o !== i); } return s === 'bad' ? 'wait' : s; }); xlast = 1; }
  xdir = $('#xd').value; xt0 = performance.now(); xn0 = xn; xwake = xt0 + XAWAKE; xnaps = 0; if (!xbeat) { xlay(xnextup()); xbeat = setTimeout(xtick, XNEG); } xsave(); xshow(); };
$('#room').onpointerenter = () => { if (!xasleep()) return; xwake = performance.now() + XNAP[Math.min(xnaps++, XNAP.length - 1)]; clearTimeout(xbeat); xtick(); };
$('#xre').onclick = xreset; $$('[name=xcount]').forEach(r => r.onchange = xreset); xreset();

// ---------- Settings: an ordinary window with tabs
const dark0 = matchMedia('(prefers-color-scheme: dark)');
const theme = t => { setv.theme = t; const d = t === 'system' ? (dark0.matches ? 'dark' : 'light') : t; document.documentElement.dataset.theme = d; $$('[name=theme]').forEach(r => r.checked = r.value === d); $$('[name=stheme]').forEach(r => r.checked = r.value === t); };
let savedT; const saved = row => { $$('.sv').forEach(s => s.remove()); const s = el('span', { className: 'sv', innerHTML: TICK + 'Saved' }); s.setAttribute('role', 'status'); $('b', row).append(s); clearTimeout(savedT); savedT = setTimeout(() => s.remove(), 1800); };
const srow = (ic, name, about, ctl, wide) => { const sw = ctl?.type === 'checkbox', r = el(sw ? 'label' : 'div', { className: 'srow', innerHTML: icon(ic) }, el('span', {}, el('b', { textContent: name }), el('small', { textContent: about }))); if (ctl) { if (wide) ctl.classList.add('wideb'); r.append(ctl); } return r; };
const swi = (k, ic, name, about) => { const x = el('input', { type: 'checkbox', checked: setv[k] }); x.setAttribute('role', 'switch'); const r = srow(ic, name, about, x); x.onchange = () => { setv[k] = x.checked; saved(r); }; return r; };
const radios = (nm, opts, v, f) => opts.map(([val, t, pic]) => { const x = el('input', { type: 'radio', name: nm, value: val, checked: `${val}` === `${v}` }), l = el('label', { innerHTML: pic ?? '' }); x.onchange = () => f(val); l.prepend(x); l.append(el('span', { textContent: t })); return l; });
const group = (cls, name, kids, n) => { const g = el('div', { className: cls }, ...kids); g.setAttribute('role', 'radiogroup'); g.setAttribute('aria-label', name); if (n) g.style.setProperty('--n', n); return g; };
const strip = (x, y, w, h, n, v) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#241a12"/>` + Array.from({ length: n }, (_, i) => v ? `<rect x="${x + 2}" y="${y + 3 + i * (h / n)}" width="${w - 4}" height="${h / n - 4}" fill="${['#c98a4a', '#8fb3c9', '#7d9a5e'][i % 3]}"/>` : `<rect x="${x + 3 + i * (w / n)}" y="${y + 2}" width="${w / n - 4}" height="${h - 4}" fill="${['#c98a4a', '#8fb3c9', '#7d9a5e'][i % 3]}"/>`).join('');
const PICS = [`<svg viewBox="0 0 240 100" aria-hidden="true"><rect width="240" height="100" fill="#3a2414"/><path d="M0 12h240" stroke="#c9a37a" stroke-width="2"/>${[22, 62, 102, 142, 182].map((x, i) => strip(x, 14, 26, 70 - i % 2 * 8, 5, 1)).join('')}</svg>`, `<svg viewBox="0 0 240 100" aria-hidden="true"><rect width="240" height="100" fill="#f4f1e6"/>${[14, 40, 66].map(y => strip(14, y, 212, 20, 9)).join('')}<circle cx="150" cy="50" r="27" fill="#fff5" stroke="#222" stroke-width="5"/></svg>`];
const EXTRA = ['Scene recognition', 'Finding people', 'Finding animals'], EXA = ['Auto sees what a photo shows, such as a sunset, snow or food, and picks a look for it.', 'Makes people brighter and leaves the background alone.', 'Cull checks that the animal in a photo is sharp.'], EXM = [350, 170, 36];
let restore; const btn = (t, f) => el('button', { textContent: t, onclick: f });
const STAB = {
  General: ['gear', p => { const th = srow('theme', 'Theme', 'The same as this Mac, or always light or dark.', group('slide seg', 'Theme', radios('stheme', [['system', 'Same as Mac'], ['light', 'Light'], ['dark', 'Dark']], setv.theme, v => { theme(v); saved(th); }), 3));
    const im = srow('film', 'Import page', 'How photos look while they come off the card. Both do the same work.', group('picks', 'Import page', radios('simp', [[0, 'Drying cupboard', PICS[0]], [1, 'Light table', PICS[1]]], setv.imp, v => { impStyle(v); saved(im); })), 1); im.id = 's-imp';
    const nm = el('input', { value: setv.name, placeholder: 'Not set' }); nm.setAttribute('aria-label', 'Your name on presets you share'); const nr = srow('person', 'Your name', 'Others see it on presets you share.', nm); nm.onchange = () => { setv.name = nm.value.trim(); saved(nr); }; p.append(th, im, nr); }],
  Editing: ['fine', p => { const say2 = t => { q.replaceChildren(t + ' ', btn('Undo', () => { q.textContent = 'Taken back.'; })); }, q = el('p', { className: 'line' }); q.setAttribute('role', 'status');
    p.append(swi('learn', 'help', 'Explain each control', 'Says what a control does while you point at it.'), srow('panel', 'Edit panel', 'It shows the controls you use most. Show all of them, or start again.', el('div', { className: 'btns' }, btn('Show everything', () => say2('Every control is shown.')), btn('Reset', () => say2('The panel is as it was at first.')))), q); }],
  Library: ['library', p => { p.append(swi('paired', 'camera', 'Show camera JPEGs', "Lists the camera's own JPEGs next to their RAW files."), el('h3', { textContent: 'Copies of your library' }), el('p', { className: 'note', textContent: 'Every edit and rating, copied once a day when something changed. Photos are not part of it.' }));
    for (const [d, n] of [['Today, 09:12', '1,204 photos, 311 edited'], ['Yesterday, 18:40', '1,204 photos, 296 edited'], ['24 December, 20:05', '1,073 photos, 288 edited']]) p.append(srow('copies', d, n, btn('Restore…', e => { restore = [e.currentTarget, d]; $('#sdt').textContent = `Restore the copy of ${d}?`; $('#sdp').textContent = 'Edits and ratings go back to how they were then. Today’s library is copied first, so you can return to it. Photos are not touched.'; $('#sdlg').showModal(); })));
    p.append(el('h3', { textContent: 'Where things are' })); for (const [n, w] of [['Library', '~/Library/Application Support/rawflow'], ['Cache', '~/Library/Caches/rawflow'], ['Logs', '~/Library/Logs/rawflow']]) { const b = btn('Show in Finder'); b.setAttribute('aria-label', `Show ${n} in Finder`); p.append(srow('folder', n, w, b)); } }],
  Accounts: ['cloud', p => { const acc = (n, t) => { const r = srow('cloud', n, t), b = btn('Connect'); b.setAttribute('aria-label', `Connect ${n}`); b.onclick = () => { if (r.dataset.on) { delete r.dataset.on; b.textContent = 'Connect'; $('small', r).textContent = t; return; } b.disabled = true; b.textContent = 'Waiting…'; $('small', r).textContent = 'Finish signing in in your browser.'; setTimeout(() => { b.disabled = false; r.dataset.on = 1; b.textContent = 'Disconnect'; tickLine($('small', r), 'Connected', true); }, 1500); }; r.append(b); return r; };
    p.append(srow('cloud', 'iCloud Drive', 'Ready. It uses the account of this Mac.'), acc('Google Photos', 'Takes exported JPEGs only.')); const d = el('details', { className: 'fold' }, el('summary', { textContent: 'More places' }), el('div', {}, ...['Google Drive', 'OneDrive', 'Dropbox', 'Box', 'pCloud'].map(n => acc(n, 'Not connected')))); p.append(d); }],
  Extras: ['box', p => { p.append(el('p', { className: 'note', textContent: 'Optional downloads. They run on this Mac, also offline. Your photos are not uploaded.' })); EXTRA.forEach((n, i) => { const b = el('button', { className: 'dl' }), about = `${EXA[i]} ${EXM[i]} MB (example).`, r = srow('box', n, about, b); let t; const idle = () => { clearInterval(t); t = 0; b.style.setProperty('--p', 0); b.textContent = setv.have[i] ? 'Remove…' : 'Download'; b.setAttribute('aria-label', `${b.textContent} ${n}`); };
      b.onclick = () => { if (setv.have[i]) { setv.have[i] = 0; return idle(); } if (t) return idle(); let v = 0; b.setAttribute('aria-label', `Stop downloading ${n}`); t = setInterval(() => { v += .02; if (!b.isConnected) return clearInterval(t); if (v >= 1) { setv.have[i] = 1; idle(); tickLine($('small', r), 'Ready to use.', true); return; } b.style.setProperty('--p', v); b.textContent = `Stop · ${Math.round(v * 100)}%`; }, 50); }; idle(); p.append(r); }); }],
  About: ['details', p => { p.append(srow('details', 'rawflow', 'Version 0.0.0 (example)'), srow('licence', 'Free software', 'Licensed GPL-3.0-or-later. Its open-source parts each keep their own licence.')); }],
};
let stab = 'General'; const openTab = k => { stab = k; const p = $('#spane'); p.replaceChildren(); p.scrollTop = 0; p.setAttribute('aria-labelledby', 'st-' + k); $$('#stabs button').forEach(b => { const on = b.id === 'st-' + k; b.setAttribute('aria-selected', on); b.tabIndex = on ? 0 : -1; }); STAB[k][1](p); };
for (const k in STAB) { const b = el('button', { id: 'st-' + k, innerHTML: icon(STAB[k][0]) }, k); b.setAttribute('role', 'tab'); b.setAttribute('aria-controls', 'spane'); b.onclick = () => openTab(k); $('#stabs').append(b); }
$('#stabs').onkeydown = e => { const a = $$('#stabs button'), i = a.indexOf(document.activeElement), n = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: a.length - 1 }[e.key]; if (n === undefined) return; e.preventDefault(); const b = a[(n + a.length) % a.length]; b.focus(); b.click(); };
$('#sdno').onclick = () => $('#sdlg').close(); $('#sdyes').onclick = () => { $('#sdlg').close(); tickLine($('small', restore[0].closest('.srow')), 'Restored. Today’s library was copied first.', true); }; openTab(stab);
$$('[name=theme]').forEach(r => r.onchange = () => theme(r.value)); $$('[name=imp]').forEach(r => r.onchange = () => impStyle(+r.value));

// Motion answers a click (detail > 0), not a key.
$('#tools').classList.add('slide'); $('#tools').addEventListener('click', e => { const t = e.target.closest('button'); if (e.detail && t) bounce($('svg', t)); }); $('#stabs').addEventListener('click', e => { const t = e.target.closest('button'); if (e.detail && t) bounce($('svg', t)); });
$('#flag').addEventListener('click', e => { if (e.detail && V(cur).flag) bounce($('#flag svg')); });
$('#auto').addEventListener('click', e => { if (e.detail && !still.matches) $$('#res > *').forEach((x, i) => x.animate([{ opacity: 0, transform: 'translateY(6px)' }, { opacity: 1, transform: 'none' }], { duration: 200, delay: i * 40, easing: 'cubic-bezier(.2,0,0,1)', fill: 'backwards' })); });
$$('[data-go=imp]').forEach(a => a.addEventListener('click', () => { openTab('General'); const r = $('#s-imp'); r.classList.add('glow'); setTimeout(() => r.classList.remove('glow'), 1700); }));
thumbs(); refresh(); lib(); new ResizeObserver(() => { paint(); drawGuides(); }).observe($('#stage'));
