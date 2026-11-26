<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import Badges from '$lib/Badges.svelte';
  import PhotoView from '$lib/Photo.svelte';
  import { ui, change } from '$lib/app.svelte';
  import type { Photo } from '$lib/core';

  const photos = ui.shoot!.photos;
  let tab = $state<'queue' | 'one'>('queue');
  let i = $state(0);
  let zoom = $state(false);
  const cur = $derived(photos[i]);
  const pending = $derived(photos.filter((p) => p.suggest === 'reject' && p.cull === null));
  let unticked = $state(new Set<string>());
  const reviewed = $derived(photos.filter((p) => p.cull !== null).length);
  const kept = $derived(photos.filter((p) => p.cull === 'kept').length);
  const rejected = $derived(photos.filter((p) => p.cull === 'rejected').length);

  function decide(p: Photo, d: Photo['cull'], label: string) { change(label, [p], () => (p.cull = d)); }
  function confirmQueue() {
    const go = pending.filter((p) => !unticked.has(p.id));
    const keep = pending.filter((p) => unticked.has(p.id));
    change(`Rejected ${go.length}, kept ${keep.length}`, [...go, ...keep], () => {
      go.forEach((p) => (p.cull = 'rejected'));
      keep.forEach((p) => (p.cull = 'kept'));
    });
    unticked = new Set();
  }
  // P/X/U/Z and arrows only while the photo view has focus (WCAG 2.1.4).
  function keys(e: KeyboardEvent) {
    const k = e.key.toLowerCase();
    if (k === 'p') decide(cur, 'kept', `Kept ${cur.id}`);
    else if (k === 'x') decide(cur, 'rejected', `Rejected ${cur.id}`);
    else if (k === 'u') decide(cur, null, `Cleared ${cur.id}`);
    else if (k === 'z') zoom = !zoom;
    else if (k === 'arrowright') i = Math.min(i + 1, photos.length - 1);
    else if (k === 'arrowleft') i = Math.max(i - 1, 0);
    else return;
    e.preventDefault();
  }
</script>

<div class="top">
  <div class="counts" aria-label="Cull counts">
    <span class="chip"><Icon name="eye" /> {reviewed}/{photos.length} reviewed</span>
    <span class="chip"><Icon name="check" /> Kept {kept}</span>
    <span class="chip"><Icon name="x" /> Rejected {rejected}</span>
    <span class="chip"><Icon name="sparkle" /> Suggested {pending.length}</span>
  </div>
  <div role="tablist" class="tabs">
    <button role="tab" class="btn" aria-selected={tab === 'queue'} onclick={() => (tab = 'queue')}>Review suggestions ({pending.length})</button>
    <button role="tab" class="btn" aria-selected={tab === 'one'} onclick={() => (tab = 'one')}>One by one</button>
  </div>
</div>

{#if tab === 'queue'}
  {#if pending.length === 0}
    <div class="panel empty"><Icon name="check" size={24} /><p>Nothing flagged. Every suggestion has been reviewed.</p>
      <button class="btn primary" onclick={() => (ui.step = 'Back up')}>Next: Back up <Icon name="arrow" /></button></div>
  {:else}
    <p class="muted">rawflow suggests rejecting these. Untick any you want to keep, then confirm. Rejected photos are only hidden; nothing is deleted until you free the card.</p>
    <div class="grid">
      {#each pending as p (p.id)}
        <label class="tile panel">
          <div class="surround frame"><PhotoView photo={p} /></div>
          <span class="row">
            <input type="checkbox" checked={!unticked.has(p.id)}
              onchange={(e) => { const s = new Set(unticked); e.currentTarget.checked ? s.delete(p.id) : s.add(p.id); unticked = s; }} />
            <span class="chip warning"><Icon name={p.suggestWhy === 'blurry' ? 'blur' : 'eye-off'} /> {p.suggestWhy}</span>
          </span>
          <span class="muted small">{p.id}{p.sharpness != null ? ` · sharpness ${Math.round(p.sharpness * 100)}%` : ''}</span>
        </label>
      {/each}
    </div>
    <div class="actions">
      <button class="btn primary" onclick={confirmQueue}>Reject {pending.length - unticked.size}, keep {unticked.size}</button>
    </div>
  {/if}
{:else}
  <div class="one">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div class="surround stage" class:zoom tabindex="0" role="group" aria-label="Photo view. P keep, X reject, U clear, Z zoom, arrows move." onkeydown={keys}>
      {#if cur.suggest === 'reject' && cur.cull === null}
        <span class="chip reason warning"><Icon name="sparkle" /> Suggested reject · {cur.suggestWhy}</span>
      {/if}
      <span class="chip meta">{cur.id} · {cur.facts?.shutter ?? ''} · ISO {cur.facts?.iso ?? ''}</span>
      <div class="img"><PhotoView photo={cur} big /></div>
    </div>
    <div class="verdicts">
      {#if cur.sharpness != null}<span class="chip"><Icon name="blur" /> Sharpness {Math.round(cur.sharpness * 100)}%</span>{/if}
      {#each cur.faces ?? [] as f, n}<span class="chip {f.eyes_open ? 'success' : 'warning'}"><Icon name={f.eyes_open ? 'eye' : 'eye-off'} /> Face {n + 1}: {f.eyes_open ? 'eyes open' : 'eyes closed'}</span>{/each}
    </div>
    <div class="actions center">
      <button class="btn" onclick={() => decide(cur, 'kept', `Kept ${cur.id}`)}><Icon name="check" /> Keep <span class="kbd">P</span></button>
      <button class="btn" onclick={() => decide(cur, 'rejected', `Rejected ${cur.id}`)}><Icon name="x" /> Reject <span class="kbd">X</span></button>
      <button class="btn" onclick={() => decide(cur, null, `Cleared ${cur.id}`)}><Icon name="refresh" /> Clear <span class="kbd">U</span></button>
      <button class="btn" aria-pressed={zoom} onclick={() => (zoom = !zoom)}><Icon name="zoom" /> Zoom <span class="kbd">Z</span></button>
    </div>
    <div class="strip" role="listbox" aria-label="Filmstrip">
      {#each photos as p, n (p.id)}
        <button class="thumb" role="option" aria-selected={n === i} onclick={() => (i = n)}>
          <Badges photo={p} compact />
          <div class="surround"><PhotoView photo={p} /></div>
          <span class="small muted">{p.id}</span>
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .top { display: flex; justify-content: space-between; align-items: center; margin-bottom: 16px; gap: 16px; flex-wrap: wrap; }
  .counts, .tabs { display: flex; gap: 8px; }
  .tabs [aria-selected='true'] { background: var(--rf-accent); color: var(--rf-on-accent); border-color: var(--rf-accent); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 12px; }
  .tile { display: grid; gap: 8px; padding: 10px; cursor: pointer; }
  .frame { padding: 8px; }
  .row { display: flex; gap: 8px; align-items: center; }
  .small { font-size: 12px; }
  .actions { display: flex; gap: 8px; margin-top: 16px; justify-content: flex-end; }
  .actions.center { justify-content: center; }
  .empty { display: grid; justify-items: center; gap: 8px; padding: 40px; }
  .stage { position: relative; height: 56vh; display: flex; padding: 48px; border-radius: 8px; }
  .stage.zoom { padding: 0; }
  .img { flex: 1; display: flex; min-height: 0; }
  .reason { position: absolute; top: 12px; left: 12px; }
  .meta { position: absolute; top: 12px; right: 12px; font-family: ui-monospace, monospace; font-size: 12px; }
  .verdicts { display: flex; gap: 8px; margin-top: 10px; min-height: 30px; }
  .strip { display: flex; gap: 8px; overflow-x: auto; margin-top: 16px; padding-bottom: 6px; }
  .thumb { flex: 0 0 180px; display: grid; gap: 4px; padding: 6px; background: var(--rf-surface); border: 1px solid var(--rf-line); border-radius: 6px; cursor: pointer; text-align: left; }
  .thumb[aria-selected='true'] { border: 2px solid var(--rf-text); }
  .thumb .surround { padding: 4px; }
</style>
