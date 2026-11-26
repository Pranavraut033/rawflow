<script lang="ts">
  // The only destructive step (SPEC §3c). The shell never deletes: "Delete" only logs the plan id.
  import Icon from '$lib/Icon.svelte';
  import { Button, Dialog, Panel, Split } from '$lib/ui';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const plan = ui.shoot!.freePlan as Record<string, any>;
  let simulateVerified = $state(false); // fixture control, so the dialog can be reviewed
  const unverified = $derived(simulateVerified ? 0 : plan.unverified);
  let open = $state(false);
  let backupRejects = $state<'yes' | 'no'>('yes');
  let result = $state('');
  const remote = plan.only_copy_remotes[0];
  function confirmDelete() {
    console.info('free-card --apply', plan.plan_id, { backupRejects }); // ponytail: no sidecar yet
    result = `Would run free-card --apply ${plan.plan_id}. This shell deletes nothing.`;
    open = false;
  }
  const row = 'flex items-center gap-2';
</script>

<Split>
  <div class="grid h-full min-h-0 content-start gap-4 overflow-auto" data-overscroll>
    <section class="grid gap-3 rounded-lg border border-line bg-surface p-4">
      <h2 class="text-base font-semibold">Before the card is freed</h2>
      <ul class="grid gap-2.5">
        <li class={row}><span class="text-success"><Icon name="check" /></span>Copied to this Mac and hash-checked on import</li>
        <li class={row}>
          {#if unverified}<span class="text-warning"><Icon name="clock" /></span><span class="tabular-nums">{unverified} photos not yet verified on {remote}</span>
          {:else}<span class="text-success"><Icon name="cloud-check" /></span>All photos verified by hash on {remote}{/if}
        </li>
        <li class={row}><span class="text-muted"><Icon name="x" /></span><span class="tabular-nums">{plan.rejects} rejected {plan.rejects === 1 ? 'photo' : 'photos'}: you'll be asked whether to back up first</span></li>
      </ul>
    </section>

    <section class="grid gap-3 rounded-lg border border-line bg-surface p-4">
      <h2 class="text-base font-semibold">What gets removed</h2>
      <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2">
        <dt class="text-muted">Files</dt><dd class="tabular-nums">{plan.files} files, {gb(plan.bytes)}</dd>
        <dt class="text-muted">From</dt><dd>{plan.card}</dd>
        <dt class="text-muted">Plan</dt><dd class="selectable font-mono text-xs leading-5">{plan.plan_id}</dd>
      </dl>
      <p class="text-muted text-xs">Only files with a verified copy are removed. The card is never formatted.</p>
    </section>
    {#if result}<p role="status" class="text-muted">{result}</p>{/if}
  </div>

  {#snippet panel()}
    <Panel title="Free SD card" subtitle={plan.card}>
      {#if unverified}
        <p id="why-disabled" class="flex gap-2 text-xs"><span class="text-warning flex-none"><Icon name="clock" size={14} /></span>Waiting for backup: {plan.reasons[0]}.</p>
      {:else}
        <p class="flex gap-2 text-xs"><span class="text-success flex-none"><Icon name="cloud-check" size={14} /></span>Every photo has a verified copy. You can free the card.</p>
      {/if}
      {#snippet footer()}
        <Button class="justify-center" disabled={unverified > 0} aria-describedby={unverified ? 'why-disabled' : undefined} onclick={() => (open = true)}><Icon name="trash" /> Free SD card…</Button>
        {#if import.meta.env.DEV}
          <label class="text-muted mt-1 flex items-center gap-2 border-t border-dashed border-line pt-2 text-xs"><input type="checkbox" bind:checked={simulateVerified} /> Dev only: pretend every photo is verified</label>
        {/if}
      {/snippet}
    </Panel>
  {/snippet}
</Split>

<Dialog bind:open alert title="Delete {plan.files} files ({gb(plan.bytes)}) from {plan.card}?">
  <p>Only the files in plan <code class="font-mono text-xs">{plan.plan_id}</code> are removed, and each has a verified copy. The card is not formatted.</p>
  <fieldset class="grid gap-2 rounded-md border border-line p-3">
    <legend class="px-1 text-xs font-semibold">Back up the {plan.rejects} rejected photo first?</legend>
    <label class={row}><input type="radio" class="accent-accent" bind:group={backupRejects} value="yes" /> Yes, back up to <code class="font-mono text-xs">rejects/</code> first</label>
    <label class={row}><input type="radio" class="accent-accent" bind:group={backupRejects} value="no" /> No, delete them</label>
  </fieldset>
  <p class="text-warning flex flex-wrap items-center gap-2"><Icon name="warning" /> After this, {remote} holds the only full copy.
    <Button size="sm" variant="ghost">Keep a local copy instead</Button></p>
  {#snippet footer()}
    <!-- svelte-ignore a11y_autofocus -->
    <Button autofocus onclick={() => (open = false)}>Cancel</Button>
    <Button variant="danger" onclick={confirmDelete}><Icon name="trash" /> Delete {plan.files} files</Button>
  {/snippet}
</Dialog>
