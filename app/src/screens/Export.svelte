<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Button, Card, EmptyState, Progress } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  const shoot = ui.shoot!;
  const e = shoot.exportRun as Record<string, any>;
  const failed = e.failed as { id: string; error: string }[];
  const remaining = $derived(shoot.photos.filter((p) => p.cull !== 'rejected' && p.state !== 'exported').length);
  const changed = $derived(shoot.photos.filter((p) => p.state === 'changed').length);
  let running = $state(false);
</script>

<div class="mx-auto grid max-w-3xl gap-4">
  {#if remaining === 0 && !running}
    <EmptyState icon="file-check" title="Everything is exported" body="No photo has changed since its last export.">
      {#snippet action()}<Button variant="primary" onclick={() => (ui.step = 'Free SD card')}>Next: Free SD card <Icon name="arrow" /></Button>{/snippet}
    </EmptyState>
  {:else}
    <Card title="Export" subtitle="Full-size sRGB JPEGs. An interrupted export resumes where it stopped.">
      {#snippet actions()}
        {#if !running}<Button variant="primary" onclick={() => (running = true)}>Export remaining ({remaining})</Button>{/if}
      {/snippet}
      <dl class="grid grid-cols-[auto_1fr_auto] items-center gap-x-4 gap-y-2">
        <dt class="text-muted">Photos</dt>
        <dd class="col-span-2 tabular-nums">{remaining} to export{changed ? `, ${changed} changed since their last export` : ''}</dd>
        <dt class="text-muted">Folder</dt>
        <dd class="selectable font-mono text-xs">{e.out}</dd>
        <dd><Button size="sm" variant="ghost">Change…</Button></dd>
      </dl>
    </Card>
  {/if}

  {#if running}
    <Card>
      <Progress done={e.exported} total={e.pending} failed={failed.length} />
      {#if failed.length}
        <div role="alert" class="mt-4 rounded-md border border-line bg-bg p-3">
          <p class="text-danger flex items-center gap-1.5 font-semibold"><Icon name="warning" size={14} /> {failed.length} photos failed</p>
          <ul class="mt-2 grid gap-1">
            {#each failed as f}<li class="grid grid-cols-[100px_1fr] text-xs"><span class="selectable font-mono">{f.id}</span><span class="text-muted selectable">{f.error}</span></li>{/each}
          </ul>
        </div>
      {/if}
      <div class="mt-4 flex flex-wrap justify-between gap-2">
        <div class="flex gap-2">
          <Button onclick={() => (running = false)}>Cancel</Button>
          <Button>Retry {failed.length} failed</Button>
          <Button variant="ghost"><Icon name="folder" /> Reveal in Finder</Button>
        </div>
        <Button variant="primary" onclick={() => (ui.step = 'Free SD card')}>Next: Free SD card <Icon name="arrow" /></Button>
      </div>
    </Card>
  {/if}
</div>
