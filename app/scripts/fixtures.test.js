// Every fixture must look like `rawflow --json` output (docs/cli.md): schema 1, a command, an ok flag.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';

const dir = new URL('../fixtures/', import.meta.url);
test('fixtures match the CLI envelope', () => {
  const files = readdirSync(dir).filter((f) => f.endsWith('.json'));
  assert.ok(files.length >= 8);
  for (const f of files) {
    const d = JSON.parse(readFileSync(new URL(f, dir), 'utf8'));
    assert.equal(d.schema, 1, f);
    assert.equal(typeof d.ok, 'boolean', f);
    assert.ok(typeof d.command === 'string', f);
  }
});
test('every photo has a reason', () => {
  const s = JSON.parse(readFileSync(new URL('status.json', dir), 'utf8'));
  for (const p of s.photos) assert.ok(p.reason, p.id);
});
