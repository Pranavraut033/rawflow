<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Button, EmptyState, Panel, Progress, Split, ThumbGrid } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  const shoot = ui.shoot!;
  const e = shoot.exportRun as Record<string, any>;
  const failed = e.failed as { id: string; error: string }[];
  const todo = $derived(shoot.photos.filter((p) => p.cull !== 'rejected' && p.state !== 'exported'));
  const changed = $derived(todo.filter((p) => p.state === 'changed').length);
  let running = $state(false);
</script>

{#if todo.length === 0 && !running}
  <EmptyState icon="file-check" title="Everything is exported" body="No photo has changed since its last export.">
    {#snippet action()}<Button variant="primary" onclick={() => (ui.step = 'Free SD card')}>Next: Free SD card <Icon name="arrow" /></Button>{/snippet}
  </EmptyState>
{:else}
<Split>
  <div class="grid h-full min-h-0 grid-rows-[auto_auto_minmax(0,1fr)] gap-3">
    <h1 class="text-lg font-semibold tabular-nums">{todo.length} to export{changed ? `, ${changed} changed since their last export` : ''}</h1>
    {#if running}
      <div class="grid gap-3 rounded-lg border border-line bg-surface p-4">
        <Progress done={e.exported} total={e.pending} failed={failed.length} />
        {#if failed.length}
          <div role="alert" class="rounded-md border border-line bg-bg p-3">
            <p class="text-danger flex items-center gap-1.5 font-semibold"><Icon name="warning" size={14} /> {failed.length} photos failed</p>
            <ul class="mt-2 grid gap-1">
              {#each failed as f}<li class="grid grid-cols-[100px_1fr] text-xs"><span class="selectable font-mono">{f.id}</span><span class="text-muted selectable">{f.error}</span></li>{/each}
            </ul>
          </div>
        {/if}
      </div>
    {:else}<span></span>{/if}
    <div class="min-h-0 overflow-auto" data-overscroll>
      <ThumbGrid photos={todo} label="Photos to export" looks
        chip={(p) => (p.state === 'changed' ? { tone: 'warning', icon: 'refresh', text: 'Changed' } : null)} />
    </div>
  </div>

  {#snippet panel()}
    <Panel title="Export" subtitle="An interrupted export resumes where it stopped.">
      <dl class="grid gap-3 text-xs">
        <div><dt class="text-muted">Format</dt><dd>JPEG, sRGB, full size</dd></div>
        <div><dt class="text-muted">Folder</dt>
          <dd class="flex items-center justify-between gap-2"><span class="selectable truncate font-mono">{e.out}</span><Button size="sm" variant="ghost">Change…</Button></dd></div>
      </dl>
      {#snippet footer()}
        {#if !running}
          <Button variant="primary" class="justify-center" onclick={() => (running = true)}>Export {todo.length} photos</Button>
        {:else}
          <div class="flex gap-2">
            <Button class="flex-1 justify-center" onclick={() => (running = false)}>Cancel</Button>
            {#if failed.length}<Button class="flex-1 justify-center">Retry {failed.length} failed</Button>{/if}
          </div>
          <Button variant="ghost" class="justify-center"><Icon name="folder" /> Reveal in Finder</Button>
          <Button variant="primary" class="justify-center" onclick={() => (ui.step = 'Free SD card')}>Next: Free SD card <Icon name="arrow" /></Button>
        {/if}
      {/snippet}
    </Panel>
  {/snippet}
</Split>
{/if}
