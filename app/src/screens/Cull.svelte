<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import PhotoView from '$lib/Photo.svelte';
  import { Badge, Button, Card, EmptyState, FilterChip, Panel, PhotoTile, Split } from '$lib/ui';
  import Badges from '$lib/Badges.svelte';
  import { ui, change, undo } from '$lib/app.svelte';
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
  const why = (p: Photo) => (p.suggestWhy === 'blurry' ? 'blur' : 'eye-off');
</script>

<div class="grid h-full min-h-0 grid-rows-[auto_minmax(0,1fr)] gap-4">
<div class="flex flex-wrap items-center justify-between gap-3">
  <div class="flex flex-wrap gap-2" aria-label="Cull counts">
    <Badge icon="eye"><span class="tabular-nums">{reviewed}/{photos.length}</span> reviewed</Badge>
    <Badge tone="success" icon="check">Kept <span class="tabular-nums">{kept}</span></Badge>
    <Badge tone="danger" icon="x">Rejected <span class="tabular-nums">{rejected}</span></Badge>
    <Badge tone="warning" icon="sparkle">Suggested <span class="tabular-nums">{pending.length}</span></Badge>
  </div>
  <div class="flex items-center gap-2">
    <Button variant="ghost" size="sm" disabled={!ui.undo.length} onclick={undo}><Icon name="undo" size={13} /> Undo</Button>
    <div role="group" aria-label="Cull mode" class="flex gap-1 rounded-md border border-line bg-bg p-0.5">
      <FilterChip icon="sparkle" label="Review suggestions" count={pending.length} pressed={tab === 'queue'} onclick={() => (tab = 'queue')} />
      <FilterChip icon="eye" label="One by one" count={photos.length} pressed={tab === 'one'} onclick={() => (tab = 'one')} />
    </div>
  </div>
</div>

{#if tab === 'queue'}
<div class="min-h-0 overflow-auto" data-overscroll>
  {#if pending.length === 0}
    <EmptyState title="Nothing left to review" body="Every suggested reject has been decided. Rejected photos are only hidden until you free the card.">
      {#snippet action()}<Button variant="primary" onclick={() => (ui.step = 'Back up')}>Next: Back up <Icon name="arrow" /></Button>{/snippet}
    </EmptyState>
  {:else}
    <Card title="Suggested rejects" subtitle="Untick any you want to keep, then confirm. Nothing is deleted until you free the card.">
      {#snippet actions()}<Button variant="primary" onclick={confirmQueue}>Reject {pending.length - unticked.size}, keep {unticked.size}</Button>{/snippet}
      <div class="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
        {#each pending as p (p.id)}
          <label class="grid gap-2 rounded-md border border-line bg-bg p-2 has-[:checked]:border-fg">
            <div class="bg-surround rounded-sm p-2"><PhotoView photo={p} /></div>
            <span class="flex items-center gap-2">
              <input type="checkbox" class="size-4 accent-accent" checked={!unticked.has(p.id)}
                onchange={(e) => { const s = new Set(unticked); e.currentTarget.checked ? s.delete(p.id) : s.add(p.id); unticked = s; }} />
              <Badge tone="warning" icon={why(p)}>{p.suggestWhy}</Badge>
              <span class="text-muted ml-auto font-mono text-xs">{p.id}</span>
            </span>
            {#if p.sharpness != null}<span class="text-muted text-xs tabular-nums">Sharpness {Math.round(p.sharpness * 100)}%</span>{/if}
          </label>
        {/each}
      </div>
    </Card>
  {/if}
</div>
{:else}
  <Split>
    <div class="grid h-full min-h-0 grid-rows-[minmax(0,1fr)_auto] gap-3">
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div class="bg-surround relative flex min-h-0 rounded-lg {zoom ? 'p-0' : 'p-12'}" tabindex="0" role="group"
        aria-label="Photo {cur.id}. P keep, X reject, U clear, Z zoom, arrow keys move." onkeydown={keys}>
        <div class="absolute inset-x-3 top-3 z-10"><Badges photo={cur} /></div>
        <div class="flex min-h-0 flex-1"><PhotoView photo={cur} big /></div>
        <Badge class="absolute bottom-3 left-3 font-mono">{cur.id} · {i + 1}/{photos.length}</Badge>
      </div>
      <div class="flex gap-2 overflow-x-auto pb-1" role="listbox" aria-label="Filmstrip" data-overscroll>
        {#each photos as p, n (p.id)}
          <div class="w-36 flex-none"><PhotoTile photo={p} role="option" selected={n === i} onclick={() => (i = n)} /></div>
        {/each}
      </div>
    </div>

    {#snippet panel()}
      <Panel title={cur.id} subtitle={[cur.facts?.shutter, cur.facts?.iso && `ISO ${cur.facts.iso}`].filter(Boolean).join(' · ')}>
        {#snippet head()}
          {#if cur.suggest === 'reject' && cur.cull === null}
            <p class="flex gap-2 rounded-md border border-line bg-bg p-2.5 text-xs">
              <span class="text-warning mt-px flex-none"><Icon name="sparkle" size={14} /></span>
              <span><strong>Suggested reject:</strong> {cur.suggestWhy}</span>
            </p>
          {/if}
        {/snippet}
        <div class="grid gap-4">
          <div class="flex flex-wrap gap-2">
            {#if cur.sharpness != null}<Badge icon="blur" tone={cur.sharpness < 0.3 ? 'warning' : 'neutral'}>Sharpness {Math.round(cur.sharpness * 100)}%</Badge>{/if}
            {#each cur.faces ?? [] as f, n}<Badge tone={f.eyes_open ? 'success' : 'warning'} icon={f.eyes_open ? 'eye' : 'eye-off'}>Face {n + 1}: {f.eyes_open ? 'eyes open' : 'eyes closed'}</Badge>{/each}
          </div>
          {#if cur.facts}
            <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-xs">
              {#each Object.entries(cur.facts) as [k, v]}<dt class="text-muted">{k.replace('_', ' ')}</dt><dd class="selectable tabular-nums">{v}</dd>{/each}
            </dl>
          {/if}
        </div>
        {#snippet footer()}
          <Button variant="primary" class="justify-center" onclick={() => decide(cur, 'kept', `Kept ${cur.id}`)}><Icon name="check" /> Keep <kbd class="text-xs opacity-80">P</kbd></Button>
          <div class="flex gap-2">
            <Button class="flex-1 justify-center" onclick={() => decide(cur, 'rejected', `Rejected ${cur.id}`)}><Icon name="x" /> Reject <kbd class="text-muted text-xs">X</kbd></Button>
            <Button class="flex-1 justify-center" onclick={() => decide(cur, null, `Cleared ${cur.id}`)}><Icon name="refresh" /> Clear <kbd class="text-muted text-xs">U</kbd></Button>
          </div>
          <Button variant="ghost" class="justify-center" aria-pressed={zoom} onclick={() => (zoom = !zoom)}><Icon name="zoom" /> Zoom <kbd class="text-muted text-xs">Z</kbd></Button>
        {/snippet}
      </Panel>
    {/snippet}
  </Split>
{/if}
</div>
