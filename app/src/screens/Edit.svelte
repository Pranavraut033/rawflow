<script lang="ts">
  // Edit: big preview + filmstrip on the left, look inspector on the right.
  import Icon from '$lib/Icon.svelte';
  import Badges from '$lib/Badges.svelte';
  import PhotoView from '$lib/Photo.svelte';
  import { Badge, Button, EmptyState, Field, FilterChip, PhotoTile } from '$lib/ui';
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
  const filters: [F, string, string][] = [['all', 'All', 'check'], ['backed', 'Backed up', 'cloud-check'], ['exported', 'Exported', 'file-check'], ['left', 'Left', 'clock'], ['changed', 'Changed', 'refresh']];

  // Focus = the photo in the preview. Selection = what Apply targets (⌘/shift-click adds).
  let focusId = $state<string | null>(null);
  let sel = $state(new Set<string>());
  const focus = $derived(shown.find((p) => p.id === focusId) ?? shown[0]);
  const selected = $derived(shown.filter((p) => sel.has(p.id)));
  const targets = $derived(selected.length ? selected : focus ? [focus] : []);
  function pick(p: Photo, e?: MouseEvent) {
    const s = new Set(e && (e.metaKey || e.shiftKey) ? sel : []);
    e && (e.metaKey || e.shiftKey) && s.has(p.id) ? s.delete(p.id) : s.add(p.id);
    sel = s; focusId = p.id;
    document.getElementById(`film-${p.id}`)?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }

  // Pending look + strength: previewed live, written only by Apply.
  let look = $state('');
  let strength = $state(100);
  let before = $state(false);
  $effect(() => { look = focus?.preset ?? ''; strength = Math.round((focus?.strength ?? 1) * 100); });
  const preset = (id: string) => shoot.presets.find((p) => p.id === id);
  const presetName = (id: string) => preset(id)?.name ?? id;
  function apply() {
    const t = targets;
    change(`Applied ${presetName(look)} ${strength}% to ${t.length}`, t, () =>
      t.forEach((p) => {
        p.preset = look; p.strength = strength / 100; p.lookSource = 'manual';
        if (p.state === 'exported') p.state = 'changed';
      }));
  }
  function keys(e: KeyboardEvent) {
    const i = shown.indexOf(focus);
    if (e.key === 'ArrowRight' && i < shown.length - 1) pick(shown[i + 1]);
    else if (e.key === 'ArrowLeft' && i > 0) pick(shown[i - 1]);
    else if (e.key === '\\') before = !before;
    else return;
    e.preventDefault();
  }
</script>

<div class="grid h-full min-h-0 grid-cols-[minmax(0,1fr)_320px] gap-4">
  <section class="grid min-h-0 min-w-0 grid-rows-[auto_minmax(0,1fr)_auto] gap-3">
    <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Filter photos">
      {#each filters as [f, label, icon]}
        <FilterChip {icon} {label} count={f === 'backed' ? `${n(f)}/${kept.length}` : n(f)} pressed={filter === f}
          onclick={() => (filter = filter === f ? 'all' : f)} />
      {/each}
      <span class="flex-1"></span>
      <Button size="sm" aria-pressed={before} onclick={() => (before = !before)}><Icon name="eye" size={13} /> Before <kbd class="text-muted text-xs">\</kbd></Button>
      <Button variant="ghost" size="sm" disabled={!ui.undo.length} onclick={undo}><Icon name="undo" size={13} /> Undo</Button>
    </div>

    {#if !focus}
      <div class="row-span-2"><EmptyState icon="eye" title="No photos match this filter" body="Try another count above, or show every kept photo.">
        {#snippet action()}<Button onclick={() => (filter = 'all')}>Show all</Button>{/snippet}
      </EmptyState></div>
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div class="bg-surround relative flex min-h-0 rounded-lg p-12" tabindex="0" role="group" onkeydown={keys}
        aria-label="Preview of {focus.id}. Left and right arrows move, backslash shows before.">
        <div class="absolute inset-x-3 top-3"><Badges photo={focus} /></div>
        <div class="flex min-h-0 flex-1"><PhotoView photo={focus} big look={before ? undefined : look} strength={strength / 100} /></div>
        <Badge class="absolute bottom-3 left-3 font-mono">
          {focus.id} · {before ? 'Before' : `${presetName(look)} ${strength}%`}
        </Badge>
      </div>

      <div class="flex gap-2 overflow-x-auto pb-1" role="listbox" aria-label="Filmstrip" aria-multiselectable="true" data-overscroll>
        {#each shown as p (p.id)}
          <div id="film-{p.id}" class="w-36 flex-none">
            <PhotoTile photo={p} role="option" selected={p === focus || sel.has(p.id)} onclick={(e) => pick(p, e)}>
              {#snippet caption()}<span class="block truncate">{presetName(p.preset)}</span>{/snippet}
            </PhotoTile>
          </div>
        {/each}
      </div>
    {/if}
  </section>

  {#if focus}
  <aside class="grid min-h-0 grid-rows-[auto_minmax(0,1fr)_auto] rounded-lg border border-line bg-surface" aria-label="Look">
    <div class="grid gap-3 border-b border-line p-4">
      <h2 class="text-base font-semibold">{selected.length > 1 ? `${selected.length} selected` : focus.id}</h2>
      <p class="flex gap-2 rounded-md border border-line bg-bg p-2.5 text-xs">
        <span class="text-warning mt-px flex-none"><Icon name="sparkle" size={14} /></span>
        <span class="selectable"><strong>Why:</strong> {focus.reason}</span>
      </p>
    </div>

    <div class="min-h-0 overflow-auto p-4" data-overscroll>
      <h3 class="mb-2 text-xs font-semibold">Looks</h3>
      <ul class="grid grid-cols-2 gap-2">
        {#each shoot.presets as p (p.id)}
          {@const suggested = p.id === focus.preset && focus.lookSource === 'auto'}
          <li><button type="button" aria-pressed={look === p.id} onclick={() => (look = p.id)}
            class="grid w-full gap-1 rounded-md border border-transparent p-1 text-left hover:bg-bg aria-pressed:border-fg aria-pressed:bg-bg">
            <span class="bg-surround block rounded-sm p-1"><PhotoView photo={focus} look={p.id} strength={strength / 100} /></span>
            <span class="flex min-w-0 items-center gap-1 text-xs">
              <span class="truncate">{p.name}</span>
              {#if suggested}<span class="text-warning flex-none" title="Suggested"><Icon name="sparkle" size={12} /></span><span class="sr-only">(suggested)</span>{/if}
            </span>
          </button></li>
        {/each}
      </ul>
    </div>

    <div class="grid gap-3 border-t border-line p-4">
      {#if preset(look)}<p class="text-muted truncate text-xs">{presetName(look)} by {preset(look)!.by.join(', ')} · {preset(look)!.license}</p>{/if}
      <Field label="Strength" value="{strength}%">
        <input type="range" min="0" max="150" step="5" bind:value={strength} aria-valuetext="{strength}%" class="accent-accent w-full" />
      </Field>
      <div class="flex gap-2">
        <Button variant="primary" class="flex-1 justify-center" onclick={apply}>Apply to {targets.length} {targets.length > 1 ? 'photos' : 'photo'}</Button>
        <Button variant="ghost" disabled={strength === 100} onclick={() => (strength = 100)}>Reset</Button>
      </div>
      <p class="text-muted text-xs">⌘-click the filmstrip to select more. Apply can be undone.</p>
      <Button variant="ghost" class="justify-center" onclick={() => (ui.step = 'Export')}>Next: Export <Icon name="arrow" /></Button>
    </div>
  </aside>
  {/if}
</div>
