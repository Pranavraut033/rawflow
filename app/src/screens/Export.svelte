<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { ui } from '$lib/app.svelte';
  const shoot = ui.shoot!;
  const e = shoot.exportRun as Record<string, any>;
  const failed = e.failed as { id: string; error: string }[];
  const remaining = $derived(shoot.photos.filter((p) => p.cull !== 'rejected' && p.state !== 'exported').length);
  const changed = $derived(shoot.photos.filter((p) => p.state === 'changed').length);
  let running = $state(false);
</script>

<section class="wrap">
  <div class="panel">
    <h1>Export</h1>
    <p>{remaining} photos to export{changed ? `, including ${changed} changed since their last export` : ''}.</p>
    <p>To <code>{e.out}</code> <button class="btn">Change…</button></p>
    <p class="muted">Full-size sRGB JPEGs. An interrupted export resumes where it stopped.</p>
    {#if !running}<button class="btn primary" onclick={() => (running = true)}>Export remaining ({remaining})</button>{/if}
  </div>

  {#if running}
  <div class="panel">
    <h2>{e.exported}/{e.pending} exported · <span class="danger">{failed.length} failed</span></h2>
    <div class="progress" role="progressbar" aria-valuemin="0" aria-valuemax={e.pending} aria-valuenow={e.exported}
      aria-valuetext="{e.exported} of {e.pending}, {failed.length} failed"><div style:width="{(100 * e.exported) / e.pending}%"></div></div>
    {#if failed.length}
      <ul class="failed" aria-label="Failed photos">
        {#each failed as f}<li><span class="danger"><Icon name="x" size={14} /> {f.id}</span><span class="muted">{f.error}</span></li>{/each}
      </ul>
    {/if}
    <div class="actions">
      <button class="btn" onclick={() => (running = false)}>Cancel</button>
      <button class="btn">Retry {failed.length} failed</button>
      <button class="btn"><Icon name="folder" /> Reveal in Finder</button>
      <button class="btn primary" onclick={() => (ui.step = 'Free SD card')}>Next: Free SD card <Icon name="arrow" /></button>
    </div>
  </div>
  {/if}
</section>

<style>
  .wrap { max-width: 760px; margin: 0 auto; display: grid; gap: 16px; }
  .failed { list-style: none; padding: 0; display: grid; gap: 6px; }
  .failed li { display: flex; gap: 16px; } .failed span { display: inline-flex; gap: 4px; align-items: center; }
  .actions { display: flex; gap: 8px; justify-content: flex-end; flex-wrap: wrap; }
</style>
