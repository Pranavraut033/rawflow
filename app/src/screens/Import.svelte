<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Button, Card, Field, Progress, inputCls } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const r = ui.shoot!.imported as Record<string, any>;
  let name = $state('Harbour walk');
  let done = $state(false);
</script>

<div class="mx-auto grid max-w-2xl gap-4">
  <Card>
    <div class="flex items-center gap-4">
      <span class="text-muted"><Icon name="card" size={32} /></span>
      <div class="min-w-0">
        <h1 class="text-xl font-semibold">{r.card}</h1>
        <p class="text-muted tabular-nums">{r.photos_found} photos · {gb(r.bytes_copied)} · <span class="selectable font-mono text-xs">{r.source}</span></p>
      </div>
    </div>
  </Card>

  <Card>
    <div class="grid gap-4">
      <Field label="Shoot name" hint="Used for the backup and export folders."><input class={inputCls} bind:value={name} /></Field>
      <ul class="grid gap-2">
        <li class="flex items-center gap-2"><span class="text-success"><Icon name="check" /></span>{r.jpeg_pairs} RAW+JPEG pairs count as one photo each.</li>
        <li class="flex items-center gap-2"><span class="text-warning"><Icon name="warning" /></span>
          {r.videos} videos ({gb(r.video_bytes)}) are not edited.<Button size="sm" variant="ghost">Move videos…</Button></li>
        <li class="flex items-start gap-2"><span class="text-muted mt-0.5"><Icon name="folder" /></span>
          <span>Working copy in <code class="font-mono text-xs">{r.cache_dir}</code>. It's a cache macOS may clear; rawflow refills it from the card or the backup.</span></li>
      </ul>
      <p class="flex items-center gap-2 border-t border-line pt-4"><span class="text-success"><Icon name="check" /></span>Originals stay on the card until you free it.</p>
    </div>
  </Card>

  {#if !done}
    <div class="flex justify-end"><Button variant="primary" onclick={() => (done = true)}>Import {r.photos_found} photos</Button></div>
  {:else}
    <Card>
      <div class="grid gap-3" role="status">
        <Progress done={r.imported} total={r.photos_found} failed={r.conflicts.length} detail="{Math.round(r.seconds)} s" />
        <p class="text-muted">Every copy was re-read and its hash checked.</p>
        <div class="flex justify-end"><Button variant="primary" onclick={() => (ui.step = 'Cull')}>Next: Cull <Icon name="arrow" /></Button></div>
      </div>
    </Card>
  {/if}
</div>
