<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Badge, Button, Panel, Progress, Split } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const b = ui.shoot!.backupRun as Record<string, any>;
  const rows = b.photos as { id: string; state: 'verified' | 'running' | 'pending'; bytes: number }[];
  let target = $state<'gdrive' | 'rclone'>('gdrive');
  let localCopy = $state(false);
  const done = rows.filter((r) => r.state === 'verified');
  const now = rows.filter((r) => r.state === 'running');
  const waiting = rows.filter((r) => r.state === 'pending');
  const total = rows.reduce((a, r) => a + r.bytes, 0);
  const doneBytes = done.reduce((a, r) => a + r.bytes, 0);
  const S = {
    verified: { icon: 'cloud-check', text: 'Backed up', tone: 'info' },
    running: { icon: 'cloud-up', text: 'Backing up', tone: 'info' },
    pending: { icon: 'clock', text: 'Waiting', tone: 'muted' },
  } as const;
  const opt = 'flex items-center gap-3 rounded-md border border-line bg-bg p-2.5 has-[:checked]:border-fg';
</script>

{#snippet fileRow(r: (typeof rows)[number])}
  {@const s = S[r.state]}
  <li class="grid grid-cols-[1fr_80px_130px] items-center py-1.5">
    <span class="selectable font-mono text-xs">{r.id}</span>
    <span class="text-muted text-xs tabular-nums">{gb(r.bytes)}</span>
    <Badge tone={s.tone} icon={s.icon} class="justify-self-start">{s.text}</Badge>
  </li>
{/snippet}

<Split>
  <div class="grid h-full min-h-0 content-start gap-4 overflow-auto" data-overscroll>
    <div class="grid gap-2 rounded-lg border border-line bg-surface p-4">
      <Progress done={done.length} total={rows.length} unit="verified" detail="{gb(doneBytes)} of {gb(total)} · ~1 min left" />
      <p class="text-muted flex items-center gap-1 text-xs">A photo counts as <Icon name="cloud-check" size={12} /> backed up only after its {b.verify.toUpperCase()} hash on the remote matches.</p>
    </div>

    <section class="grid gap-1">
      <h2 class="text-xs font-semibold">Now</h2>
      {#if now.length}<ul class="divide-y divide-line">{#each now as r (r.id)}{@render fileRow(r)}{/each}</ul>
      {:else}<p class="text-muted text-xs">Nothing is uploading.</p>{/if}
    </section>

    <section class="grid gap-1">
      <h2 class="text-xs font-semibold">Needs attention</h2>
      <p class="text-muted flex items-center gap-1.5 text-xs"><span class="text-success"><Icon name="check" size={12} /></span>Nothing failed. {waiting.length} waiting in the queue.</p>
    </section>

    <details class="group rounded-md border border-line">
      <summary class="flex cursor-default items-center gap-2 p-2.5 text-xs font-semibold">
        <span class="transition-transform group-open:rotate-90"><Icon name="arrow" size={12} /></span>All {rows.length} files
      </summary>
      <ul class="divide-y divide-line border-t border-line px-2.5">{#each rows as r (r.id)}{@render fileRow(r)}{/each}</ul>
    </details>
  </div>

  {#snippet panel()}
    <Panel title="Back up" subtitle="Copies every kept and rejected photo, then checks each copy's hash on the remote.">
      <div class="grid gap-4">
        <fieldset class="grid gap-2">
          <legend class="mb-1 text-xs font-semibold">Destination</legend>
          <label class={opt}><input type="radio" class="accent-accent" bind:group={target} value="gdrive" />
            <span class="flex-1">Google Drive</span><Badge tone="info">Recommended</Badge></label>
          <label class={opt}><input type="radio" class="accent-accent" bind:group={target} value="rclone" />
            <span class="flex-1">My rclone remote</span></label>
        </fieldset>
        <p class="selectable text-muted break-all font-mono text-xs">{b.dest}</p>
        <label class="flex items-center gap-2"><input type="checkbox" class="accent-accent" bind:checked={localCopy} /> Also keep a local copy</label>
      </div>
      {#snippet footer()}
        <Button variant="primary" class="justify-center" onclick={() => (ui.step = 'Edit')}>Continue to Edit while this runs <Icon name="arrow" /></Button>
        <Button variant="ghost" class="justify-center">Cancel backup</Button>
      {/snippet}
    </Panel>
  {/snippet}
</Split>
