<script lang="ts">
  // The only destructive step (SPEC §3c). The shell never deletes: "Delete" only logs the plan id.
  import Icon from '$lib/Icon.svelte';
  import { Button, Card, Dialog } from '$lib/ui';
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

<div class="mx-auto grid max-w-3xl gap-4">
  <Card title="Free SD card" subtitle="Removes only files that have a verified copy. The card is never formatted.">
    <ul class="grid gap-2">
      <li class={row}><span class="text-success"><Icon name="check" /></span>Copied to this Mac and hash-checked on import</li>
      <li class={row}>
        {#if unverified}<span class="text-warning"><Icon name="clock" /></span><span class="tabular-nums">{unverified} photos not yet verified on {remote}</span>
        {:else}<span class="text-success"><Icon name="cloud-check" /></span>All photos verified by hash on {remote}{/if}
      </li>
    </ul>
    <div class="mt-4 flex items-center gap-3 border-t border-line pt-4">
      <Button disabled={unverified > 0} aria-describedby={unverified ? 'why-disabled' : undefined} onclick={() => (open = true)}><Icon name="trash" /> Free SD card…</Button>
      {#if unverified}<p id="why-disabled" class="text-muted">Waiting for backup: {plan.reasons[0]}.</p>{/if}
    </div>
    {#if result}<p role="status" class="text-muted mt-3">{result}</p>{/if}
  </Card>
  <label class="text-muted flex items-center gap-2 text-xs"><input type="checkbox" bind:checked={simulateVerified} /> Fixture: pretend every photo is verified</label>
</div>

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
