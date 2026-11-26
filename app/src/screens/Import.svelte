<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const r = ui.shoot!.imported as Record<string, any>;
  let name = $state('Harbour walk');
  let done = $state(false);
</script>

<section class="wrap">
  <div class="panel card">
    <Icon name="card" size={28} />
    <div><h1>{r.card} · {r.photos_found} photos · {gb(r.bytes_copied)}</h1><p class="muted">Found at {r.source}</p></div>
  </div>

  <div class="panel">
    <label class="field"><span>Shoot name</span><input bind:value={name} /></label>
    <ul class="notes">
      <li><Icon name="check" /> {r.jpeg_pairs} RAW+JPEG pairs count as one photo each.</li>
      <li><Icon name="warning" /> {r.videos} videos found ({gb(r.video_bytes)}). Videos are not edited. <button class="link">Move videos…</button></li>
      <li><Icon name="folder" /> Working copy: <code>{r.cache_dir}</code> (a cache macOS may clear; it can be refilled from the card or the backup).</li>
    </ul>
    <p class="reassure"><Icon name="check" /> Originals stay on the card until you free it.</p>
    {#if !done}
      <button class="btn primary" onclick={() => (done = true)}>Import {r.photos_found} photos</button>
    {:else}
      <div role="status">
        <p>Imported {r.imported} of {r.photos_found} · {r.conflicts.length} conflicts · {Math.round(r.seconds)} s. Every copy was re-read and its hash checked.</p>
        <button class="btn primary" onclick={() => (ui.step = 'Cull')}>Next: Cull <Icon name="arrow" /></button>
      </div>
    {/if}
  </div>
</section>

<style>
  .wrap { max-width: 720px; margin: 24px auto; display: grid; gap: 16px; }
  .card { display: flex; gap: 16px; align-items: center; }
  .card p { margin: 0; }
  .field { display: grid; gap: 4px; margin-bottom: 12px; }
  input { background: var(--rf-bg); border: 1px solid var(--rf-line); border-radius: 6px; padding: 8px; }
  .notes { list-style: none; padding: 0; display: grid; gap: 8px; }
  .notes li { display: flex; gap: 8px; align-items: center; }
  .reassure { display: flex; gap: 8px; align-items: center; color: var(--rf-success); }
  .link { background: none; border: 0; color: var(--rf-text); text-decoration: underline; cursor: pointer; padding: 0; }
  code { font-size: 12px; }
</style>
