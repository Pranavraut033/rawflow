<script lang="ts">
  import Icon from '$lib/Icon.svelte';
  import { Badge, Button, Card, Progress } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const b = ui.shoot!.backupRun as Record<string, any>;
  const rows = b.photos as { id: string; state: 'verified' | 'running' | 'pending'; bytes: number }[];
  let target = $state<'gdrive' | 'rclone'>('gdrive');
  let localCopy = $state(false);
  const done = rows.filter((r) => r.state === 'verified');
  const total = rows.reduce((a, r) => a + r.bytes, 0);
  const doneBytes = done.reduce((a, r) => a + r.bytes, 0);
  const S = {
    verified: { icon: 'cloud-check', text: 'Backed up', tone: 'info' },
    running: { icon: 'cloud-up', text: 'Backing up', tone: 'info' },
    pending: { icon: 'clock', text: 'Waiting', tone: 'muted' },
  } as const;
  const opt = 'flex items-center gap-3 rounded-md border border-line bg-bg p-3 has-[:checked]:border-fg';
</script>

<div class="mx-auto grid max-w-3xl gap-4">
  <Card title="Back up" subtitle="Copies every kept and rejected photo, then checks each copy's hash on the remote.">
    <fieldset class="grid gap-2">
      <legend class="sr-only">Destination</legend>
      <label class={opt}><input type="radio" class="accent-accent" bind:group={target} value="gdrive" />
        <span class="flex-1">Google Drive</span><Badge tone="info">Recommended</Badge></label>
      <label class={opt}><input type="radio" class="accent-accent" bind:group={target} value="rclone" />
        <span class="flex-1">My rclone remote</span></label>
    </fieldset>
    <dl class="mt-4 grid grid-cols-[auto_1fr] gap-x-4 gap-y-2">
      <dt class="text-muted">Destination</dt><dd class="selectable font-mono text-xs leading-5">{b.dest}</dd>
    </dl>
    <label class="mt-3 flex items-center gap-2"><input type="checkbox" class="accent-accent" bind:checked={localCopy} /> Also keep a local copy</label>
  </Card>

  <Card>
    <Progress done={done.length} total={rows.length} detail="{gb(doneBytes)} of {gb(total)} · ~1 min left" />
    <p class="text-muted mt-2 flex items-center gap-1 text-xs">A photo shows <Icon name="cloud-check" size={12} /> Backed up only after its {b.verify.toUpperCase()} hash on the remote matches.</p>
    <ul class="mt-3 max-h-72 divide-y divide-line overflow-auto border-y border-line" data-overscroll>
      {#each rows as r (r.id)}
        {@const s = S[r.state]}
        <li class="grid grid-cols-[1fr_80px_140px] items-center py-1.5">
          <span class="selectable font-mono text-xs">{r.id}</span>
          <span class="text-muted text-xs tabular-nums">{gb(r.bytes)}</span>
          <Badge tone={s.tone} icon={s.icon} class="justify-self-start">{s.text}</Badge>
        </li>
      {/each}
    </ul>
    <div class="mt-4 flex justify-between gap-2">
      <Button>Cancel backup</Button>
      <Button variant="primary" onclick={() => (ui.step = 'Edit')}>Continue to Edit while this runs <Icon name="arrow" /></Button>
    </div>
  </Card>
</div>
