<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Button, Field, Panel, Progress, Split, ThumbGrid, inputCls } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const r = ui.shoot!.imported as Record<string, any>;
  let name = $state('Harbour walk');
  let done = $state(false);
</script>

<Split>
  <div class="grid h-full min-h-0 grid-rows-[auto_minmax(0,1fr)_auto] gap-3">
    <div class="flex items-center gap-3">
      <span class="text-muted"><Icon name="card" size={28} /></span>
      <div class="min-w-0">
        <h1 class="text-lg font-semibold">{r.card}</h1>
        <p class="text-muted truncate tabular-nums">{r.photos_found} photos · {gb(r.bytes_copied)} · <span class="selectable font-mono text-xs">{r.source}</span></p>
      </div>
    </div>
    <div class="min-h-0 overflow-auto" data-overscroll><ThumbGrid photos={ui.shoot!.photos} label="Photos on the card" /></div>
    <p class="flex items-center gap-2 text-xs"><span class="text-warning"><Icon name="warning" size={14} /></span>
      {r.videos} videos ({gb(r.video_bytes)}) are skipped; rawflow doesn't edit video.
      <Button size="sm" variant="ghost">Move videos…</Button></p>
  </div>

  {#snippet panel()}
    <Panel title="Import" subtitle="Originals stay on the card until you free it.">
      <div class="grid gap-4">
        <Field label="Shoot name" hint="Used for the backup and export folders."><input class={inputCls} bind:value={name} /></Field>
        <ul class="grid gap-3 text-xs">
          <li class="flex gap-2"><span class="text-success flex-none"><Icon name="check" size={14} /></span>{r.jpeg_pairs} RAW+JPEG pairs count as one photo each.</li>
          <li class="flex gap-2"><span class="text-muted flex-none"><Icon name="folder" size={14} /></span>
            <span>Working copy in <code class="selectable font-mono">{r.cache_dir}</code>. macOS may clear it; rawflow refills it from the card or the backup.</span></li>
        </ul>
      </div>
      {#snippet footer()}
        {#if !done}
          <Button variant="primary" class="justify-center" onclick={() => (done = true)}>Import {r.photos_found} photos</Button>
        {:else}
          <div role="status" class="grid gap-2">
            <Progress done={r.imported} total={r.photos_found} failed={r.conflicts.length} detail="{Math.round(r.seconds)} s" />
            <p class="text-muted text-xs">Every copy was re-read and its hash checked.</p>
          </div>
          <Button variant="primary" class="justify-center" onclick={() => (ui.step = 'Cull')}>Next: Cull <Icon name="arrow" /></Button>
        {/if}
      {/snippet}
    </Panel>
  {/snippet}
</Split>
