<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import Badges from '$lib/Badges.svelte';
  import PhotoView from '$lib/Photo.svelte';
  import { ui, change } from '$lib/app.svelte';
  import type { Photo } from '$lib/core';

  const shoot = ui.shoot!;
  const kept = $derived(shoot.photos.filter((p) => p.cull !== 'rejected'));
  type F = 'all' | 'backed' | 'exported' | 'left' | 'changed';
  let filter = $state<F>('all');
  const match: Record<F, (p: Photo) => boolean> = {
    all: () => true, backed: (p) => p.backup === 'verified', exported: (p) => p.state === 'exported',
    left: (p) => p.state === 'left', changed: (p) => p.state === 'changed',
  };
  const shown = $derived(kept.filter(match[filter]));
  const n = (f: F) => kept.filter(match[f]).length;
  let sel = $state(new Set<string>());
  const selected = $derived(kept.filter((p) => sel.has(p.id)));
  const focus = $derived(selected[0] ?? shown[0]);
  let override = $state('');
  let strength = $state(100);
  $effect(() => { override = focus?.preset ?? ''; strength = Math.round((focus?.strength ?? 1) * 100); });
  const presetName = (id: string) => shoot.presets.find((p) => p.id === id)?.name ?? id;
  function toggle(p: Photo, e: MouseEvent) {
    const s = new Set(e.metaKey || e.shiftKey ? sel : []);
    s.has(p.id) ? s.delete(p.id) : s.add(p.id);
    sel = s;
  }
  function apply() {
    const targets = selected.length ? selected : [focus];
    change(`Applied ${presetName(override)} ${strength}% to ${targets.length}`, targets, () =>
      targets.forEach((p) => {
        p.preset = override; p.strength = strength / 100; p.lookSource = 'manual';
        if (p.state === 'exported') p.state = 'changed';
      }));
  }
  const filters: [F, string, string][] = [['all', 'All', 'check'], ['backed', 'Backed up', 'cloud-check'], ['exported', 'Exported', 'file-check'], ['left', 'Left', 'clock'], ['changed', 'Changed', 'refresh']];
</script>

<div class="layout">
  <section>
    <div class="filters" role="group" aria-label="Filter photos">
      {#each filters as [f, label, icon]}
        <button class="chip" aria-pressed={filter === f} onclick={() => (filter = filter === f ? 'all' : f)}>
          <Icon name={icon} /> {label} {f === 'backed' ? `${n(f)}/${kept.length}` : n(f)}</button>
      {/each}
    </div>
    {#if shown.length === 0}
      <div class="panel empty">No photos match this filter. <button class="btn" onclick={() => (filter = 'all')}>Show all</button></div>
    {:else}
      <div class="grid">
        {#each shown as p (p.id)}
          <button class="tile" aria-pressed={sel.has(p.id)} onclick={(e) => toggle(p, e)}>
            <Badges photo={p} compact />
            <div class="surround frame"><PhotoView photo={p} /></div>
            <span class="small">{presetName(p.preset)} <span class="muted">{Math.round(p.strength * 100)}%{p.lookSource === 'manual' ? ' · manual' : ''}</span></span>
          </button>
        {/each}
      </div>
    {/if}
  </section>

  {#if focus}
  <aside class="panel">
    <h2>Look for {selected.length > 1 ? `${selected.length} photos` : focus.id}</h2>
    <p class="why"><Icon name="sparkle" /> <span><strong>Why:</strong> {focus.reason}</span></p>
    <label class="field">Override
      <select bind:value={override}>{#each shoot.presets as p}<option value={p.id}>{p.name}</option>{/each}</select>
    </label>
    <label class="field">Strength <span class="muted">{strength}%</span>
      <input type="range" min="0" max="150" step="5" bind:value={strength} aria-valuetext="{strength}%" />
    </label>
    <ul class="presets" aria-label="Presets">
      {#each shoot.presets as p}
        <li><button class="preset" aria-pressed={override === p.id} onclick={() => (override = p.id)}>
          <span class="sw"></span><span><span>{p.name}</span><span class="muted small">by {p.by.join(', ')} · {p.license}</span></span>
        </button></li>
      {/each}
    </ul>
    <button class="btn primary wide" onclick={apply}>Apply to {selected.length || 1} {selected.length > 1 ? 'selected' : 'photo'}</button>
    <p class="muted small">⌘-click to select more. Applying is one-shot, with Undo.</p>
    <button class="btn wide" onclick={() => (ui.step = 'Export')}>Next: Export <Icon name="arrow" /></button>
  </aside>
  {/if}
</div>

<style>
  .layout { display: grid; grid-template-columns: 1fr 340px; gap: 16px; align-items: start; }
  .filters { display: flex; gap: 8px; margin-bottom: 12px; flex-wrap: wrap; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 10px; }
  .tile { display: grid; gap: 6px; padding: 8px; background: var(--rf-surface); border: 1px solid var(--rf-line); border-radius: 6px; cursor: pointer; text-align: left; }
  .tile[aria-pressed='true'] { border: 2px solid var(--rf-text); padding: 7px; }
  .frame { padding: 6px; }
  .small { font-size: 12px; display: grid; }
  .empty { display: flex; gap: 12px; align-items: center; }
  aside { position: sticky; top: 70px; display: grid; gap: 12px; max-height: calc(100vh - 90px); overflow: auto; }
  .why { display: flex; gap: 8px; margin: 0; padding: 8px 10px; background: var(--rf-bg); border: 1px solid var(--rf-line); border-radius: 6px; font-size: 13px; }
  .field { display: grid; gap: 4px; }
  select { background: var(--rf-bg); border: 1px solid var(--rf-line); border-radius: 6px; padding: 6px; }
  .presets { list-style: none; padding: 0; margin: 0; display: grid; gap: 4px; max-height: 260px; overflow: auto; }
  .preset { display: flex; gap: 10px; width: 100%; padding: 6px; background: none; border: 1px solid transparent; border-radius: 6px; cursor: pointer; text-align: left; }
  .preset[aria-pressed='true'] { border-color: var(--rf-text); }
  .sw { width: 44px; height: 30px; flex: none; border-radius: 3px; background: var(--rf-photo-surround); }
  .wide { width: 100%; justify-content: center; }
</style>
