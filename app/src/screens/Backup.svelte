<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const b = ui.shoot!.backupRun as Record<string, any>;
  const rows = b.photos as { id: string; state: string; bytes: number }[];
  let target = $state<'gdrive' | 'rclone'>('gdrive');
  let localCopy = $state(false);
  const done = rows.filter((r) => r.state === 'verified');
  const total = rows.reduce((a, r) => a + r.bytes, 0);
  const doneBytes = done.reduce((a, r) => a + r.bytes, 0);
  const S: Record<string, [string, string, string]> = {
    verified: ['cloud-check', 'Backed up', 'info'], running: ['cloud-up', 'Backing up', 'info'], pending: ['clock', 'Waiting', 'muted'],
  };
</script>

<section class="wrap">
  <div class="panel">
    <h1>Back up</h1>
    <fieldset>
      <legend class="muted">Where to</legend>
      <label class="opt"><input type="radio" bind:group={target} value="gdrive" /> Google Drive <span class="chip">Recommended</span></label>
      <label class="opt"><input type="radio" bind:group={target} value="rclone" /> My rclone remote</label>
    </fieldset>
    <p>Destination: <code>{b.dest}</code></p>
    <label class="opt"><input type="checkbox" bind:checked={localCopy} /> Also keep a local copy</label>
  </div>

  <div class="panel">
    <h2>{done.length}/{rows.length} photos · {gb(doneBytes)} of {gb(total)} · ~1 min left</h2>
    <div class="progress" role="progressbar" aria-valuemin="0" aria-valuemax={rows.length} aria-valuenow={done.length}
      aria-valuetext="{done.length} of {rows.length}, 0 failed"><div style:width="{(100 * done.length) / rows.length}%"></div></div>
    <p class="muted small">A photo shows <Icon name="cloud-check" size={13} /> Backed up only after its {b.verify.toUpperCase()} hash on the remote matches the original.</p>
    <ul class="files">
      {#each rows as r (r.id)}
        {@const [icon, text, tone] = S[r.state]}
        <li><span>{r.id}</span><span class="muted">{gb(r.bytes)}</span><span class="{tone} st"><Icon name={icon} size={14} /> {text}</span></li>
      {/each}
    </ul>
    <div class="actions">
      <button class="btn">Cancel</button>
      <button class="btn primary" onclick={() => (ui.step = 'Edit')}>Continue to Edit while this runs <Icon name="arrow" /></button>
    </div>
  </div>
</section>

<style>
  .wrap { max-width: 760px; margin: 0 auto; display: grid; gap: 16px; }
  fieldset { border: 0; padding: 0; margin: 12px 0; display: grid; gap: 8px; }
  .opt { display: flex; gap: 8px; align-items: center; }
  .small { font-size: 12px; display: flex; gap: 4px; align-items: center; }
  .files { list-style: none; padding: 0; margin: 12px 0; max-height: 300px; overflow: auto; border-top: 1px solid var(--rf-line); }
  .files li { display: grid; grid-template-columns: 1fr 80px 140px; padding: 6px 0; border-bottom: 1px solid var(--rf-line); }
  .st { display: flex; gap: 6px; align-items: center; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
