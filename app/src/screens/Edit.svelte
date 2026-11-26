<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Button, EmptyState, Field, FilterChip, PhotoTile, inputCls } from '$lib/ui';
  import { ui, change, undo } from '$lib/app.svelte';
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
  const targets = $derived(selected.length ? selected : focus ? [focus] : []);
  function apply() {
    const t = targets;
    change(`Applied ${presetName(override)} ${strength}% to ${t.length}`, t, () =>
      t.forEach((p) => {
        p.preset = override; p.strength = strength / 100; p.lookSource = 'manual';
        if (p.state === 'exported') p.state = 'changed';
      }));
  }
  const filters: [F, string, string][] = [['all', 'All', 'check'], ['backed', 'Backed up', 'cloud-check'], ['exported', 'Exported', 'file-check'], ['left', 'Left', 'clock'], ['changed', 'Changed', 'refresh']];
</script>

<div class="grid grid-cols-[1fr_320px] items-start gap-5">
  <section class="min-w-0">
    <div class="mb-3 flex flex-wrap items-center gap-2" role="group" aria-label="Filter photos">
      {#each filters as [f, label, icon]}
        <FilterChip {icon} {label} count={f === 'backed' ? `${n(f)}/${kept.length}` : n(f)} pressed={filter === f}
          onclick={() => (filter = filter === f ? 'all' : f)} />
      {/each}
      <Button variant="ghost" size="sm" class="ml-auto" disabled={!ui.undo.length} onclick={undo}><Icon name="undo" size={13} /> Undo</Button>
    </div>
    {#if shown.length === 0}
      <EmptyState icon="eye" title="No photos match this filter" body="Try another count above, or show every kept photo.">
        {#snippet action()}<Button onclick={() => (filter = 'all')}>Show all</Button>{/snippet}
      </EmptyState>
    {:else}
      <div class="grid grid-cols-[repeat(auto-fill,minmax(190px,1fr))] gap-2.5">
        {#each shown as p (p.id)}
          <PhotoTile photo={p} selected={sel.has(p.id)} onclick={(e) => toggle(p, e)}>
            {#snippet caption()}
              <span class="block truncate">{presetName(p.preset)}</span>
              <span class="text-muted tabular-nums">{Math.round(p.strength * 100)}%{p.lookSource === 'manual' ? ' · manual' : ''}</span>
            {/snippet}
          </PhotoTile>
        {/each}
      </div>
    {/if}
  </section>

  {#if focus}
  <aside class="sticky top-0 grid max-h-[calc(100vh-88px)] gap-4 overflow-auto rounded-lg border border-line bg-surface p-4" data-overscroll>
    <h2 class="text-base font-semibold">{selected.length > 1 ? `${selected.length} photos` : focus.id}</h2>
    <p class="flex gap-2 rounded-md border border-line bg-bg p-2.5 text-xs">
      <span class="text-warning mt-px"><Icon name="sparkle" size={14} /></span>
      <span class="selectable"><strong>Why:</strong> {focus.reason}</span>
    </p>
    <Field label="Look"><select class={inputCls} bind:value={override}>{#each shoot.presets as p}<option value={p.id}>{p.name}</option>{/each}</select></Field>
    <Field label="Strength" value="{strength}%">
      <input type="range" min="0" max="150" step="5" bind:value={strength} aria-valuetext="{strength}%" class="accent-accent w-full" />
    </Field>
    <ul class="-mx-1 grid max-h-64 gap-0.5 overflow-auto" aria-label="Looks" data-overscroll>
      {#each shoot.presets as p}
        <li><button type="button" aria-pressed={override === p.id} onclick={() => (override = p.id)}
          class="flex w-full items-center gap-2.5 rounded-md p-1.5 text-left hover:bg-bg aria-pressed:bg-bg aria-pressed:outline-1 aria-pressed:outline-fg">
          <span class="bg-surround h-7 w-10 flex-none rounded-sm"></span>
          <span class="min-w-0"><span class="block truncate">{p.name}</span><span class="text-muted block truncate text-xs">by {p.by.join(', ')} · {p.license}</span></span>
        </button></li>
      {/each}
    </ul>
    <div class="grid gap-2 border-t border-line pt-4">
      <Button variant="primary" class="justify-center" onclick={apply}>Apply to {targets.length} {targets.length > 1 ? 'selected' : 'photo'}</Button>
      <p class="text-muted text-xs">⌘-click to select more. Apply is one-shot, with Undo.</p>
      <Button variant="ghost" class="justify-center" onclick={() => (ui.step = 'Export')}>Next: Export <Icon name="arrow" /></Button>
    </div>
  </aside>
  {/if}
</div>
