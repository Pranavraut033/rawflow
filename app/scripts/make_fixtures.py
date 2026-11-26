#!/usr/bin/env python3
"""Regenerate app/fixtures/*.json: sample shoot data in the `rawflow --json` shapes (docs/cli.md).
Real shapes: status, look-auto, presets-list, import, export. Guessed (CLI not built yet): cull, backup, free-card-plan.
Run from repo root: python3 app/scripts/make_fixtures.py"""
import json, pathlib, random
root = pathlib.Path(__file__).resolve().parents[2]
out = root / 'app' / 'fixtures'
random.seed(7)
rules = {'sunset': ('golden-hour-boost', .8, 'warm light kept'), 'night_city': ('night-city', 1.0, ''),
         'landscape': ('vivid-landscape', .7, ''), 'people': ('warm-negative-400', .6, ''),
         'street': ('muted-slide', .7, ''), 'indoor': ('true-natural', 1.0, 'white balance checked'),
         'beach': ('clean-bright', 1.0, ''), 'forest': ('cool-negative', .6, '')}
names = {p.stem: json.loads(p.read_text())['name'] for p in (root / 'presets').glob('*.json')
         if p.stem not in ('rules', 'scenes', 'scene-embeddings')}
scenes = list(rules)
photos, looks, cull, backup = [], [], [], []
for i in range(24):
    pid = f'DSC0{4210 + i}'
    sc = scenes[i % len(scenes)]
    preset, s, extra = rules[sc]
    p_ = round(random.uniform(.36, .62), 2)
    mm, iso = random.choice([16, 24, 35, 50]), random.choice([100, 200, 400, 1600, 3200])
    sh = random.choice(['1/250', '1/125', '1/60', '1/15'])
    if iso >= 3200: s = round(s * .8, 2)
    why = f"{names[preset]} {round(s*100)}% — {sc.replace('_', ' ')} scene ({p_})" + (f', {extra}' if extra else '') + f', {mm} mm, ISO {iso}'
    if iso >= 3200: why += ', softer look at high ISO'
    state = 'exported' if i < 4 else ('changed' if i < 6 else 'left')
    photos.append({'id': pid, 'state': state, 'preset': preset, 'reason': why, 'look_source': 'manual' if i == 5 else 'auto',
                   'edit': None, 'export_path': f'~/Pictures/rawflow/2026-11-22/{pid}.jpg' if i < 6 else None})
    looks.append({'id': pid, 'preset': preset, 'strength': s, 'scene': sc, 'scene_p': p_,
                  'top': [[sc, p_], [random.choice(scenes), round(p_ - .12, 2)]],
                  'facts': {'focal_mm': mm, 'iso': iso, 'shutter': sh}, 'reason': why})
    blurry = i in (3, 9, 14, 20)
    blink = i in (7, 18)
    cull.append({'id': pid, 'decision': 'rejected' if i == 11 else ('kept' if i < 8 and not blurry and not blink else None),
                 'suggest': 'reject' if (blurry or blink) else None,
                 'why': 'blurry' if blurry else ('eyes closed' if blink else None),
                 'sharpness': round(random.uniform(.05, .2), 2) if blurry else round(random.uniform(.55, .95), 2),
                 'faces': [{'eyes_open': not blink}] if sc == 'people' or blink else []})
    backup.append({'id': pid, 'state': 'verified' if i < 18 else ('running' if i < 20 else 'pending'),
                   'bytes': random.randint(23_000_000, 26_000_000)})
counts = {k: sum(p['state'] == k for p in photos) for k in ('left', 'changed', 'exported')}
shoot = '2026-11-22'
docs = {
 'status': {'schema': 1, 'command': 'status', 'ok': True, 'shoot': shoot, 'counts': counts, 'photos': photos},
 'look-auto': {'schema': 1, 'command': 'look auto', 'ok': True, 'shoot': shoot, 'photos': looks},
 'presets-list': {'schema': 1, 'command': 'presets list', 'ok': True, 'dir': 'presets',
                  'presets': [{'id': k, 'name': v, 'version': '1.0.0', 'tags': [], 'lut': False,
                               'by': ['rawflow contributors'], 'license': 'CC0-1.0'} for k, v in sorted(names.items())]},
 'import': {'schema': 1, 'command': 'import', 'ok': True, 'shoot': shoot, 'source': '/Volumes/Untitled/DCIM', 'card': 'SONY A6100',
            'cache_dir': f'~/Library/Caches/rawflow/{shoot}', 'photos_found': 24, 'imported': 24, 'already_imported': 0,
            'jpeg_pairs': 6, 'videos': 2, 'video_bytes': 412_000_000, 'bytes_copied': 598_000_000, 'conflicts': [], 'seconds': 41.2},
 'export': {'schema': 1, 'command': 'export', 'ok': False, 'shoot': shoot, 'out': f'~/Pictures/rawflow/{shoot}', 'jobs': 3,
            'pending': 20, 'exported': 18, 'failed': [{'id': 'DSC04221', 'error': 'decode: truncated file'},
                                                       {'id': 'DSC04227', 'error': 'disk full'}], 'seconds': 96.0, 'counts': counts},
 'cull': {'schema': 1, 'command': 'cull', 'ok': True, 'shoot': shoot, '_guess': True, 'photos': cull},
 'backup': {'schema': 1, 'command': 'backup', 'ok': True, 'shoot': shoot, '_guess': True, 'remote': 'gdrive:',
            'dest': f'gdrive:rawflow/{shoot} Harbour walk', 'verify': 'md5', 'photos': backup},
 'free-card-plan': {'schema': 1, 'command': 'free-card --plan', 'ok': True, 'shoot': shoot, '_guess': True, 'plan_id': 'p-7f3a91',
                    'card': 'SONY A6100', 'files': 18, 'bytes': 448_000_000, 'unverified': 6, 'rejects': 1,
                    'only_copy_remotes': ['gdrive:'], 'reasons': ['6 photos are not hash-verified on gdrive: yet']},
}
for k, v in docs.items():
    (out / f'{k}.json').write_text(json.dumps(v, indent=1, ensure_ascii=False) + '\n')
print('wrote', len(docs), 'fixtures')
