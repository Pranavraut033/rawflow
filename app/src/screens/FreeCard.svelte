<script lang="ts">
  // The only destructive step (SPEC §3c). The shell never deletes: "Delete" only logs the plan id.
  import Icon from '$lib/Icon.svelte';
  import { ui } from '$lib/app.svelte';
  import { gb } from '$lib/core';
  const plan = ui.shoot!.freePlan as Record<string, any>;
  let simulateVerified = $state(false); // fixture control, so the dialog can be reviewed
  const unverified = $derived(simulateVerified ? 0 : plan.unverified);
  let dialog: HTMLDialogElement;
  let backupRejects = $state<'yes' | 'no'>('yes');
  let result = $state('');
  const close = () => dialog.close();
  function confirmDelete() {
    console.info('free-card --apply', plan.plan_id, { backupRejects }); // ponytail: no sidecar yet
    result = `Would run free-card --apply ${plan.plan_id} (shell only, nothing deleted).`;
    dialog.close();
  }
</script>

<section class="wrap">
  <div class="panel">
    <h1>Free SD card</h1>
    <ul class="check">
      <li class="success"><Icon name="check" /> Copied to this Mac and hash-checked on import</li>
      <li class={unverified ? 'warning' : 'success'}><Icon name={unverified ? 'clock' : 'cloud-check'} />
        {unverified ? `${unverified} photos not yet verified on ${plan.only_copy_remotes[0]}` : `All photos verified by hash on ${plan.only_copy_remotes[0]}`}</li>
    </ul>
    <button class="btn danger-outline" disabled={unverified > 0} onclick={() => dialog.showModal()}><Icon name="trash" /> Free SD card…</button>
    {#if unverified}<p class="muted" id="why">Disabled: {plan.reasons[0]}. Only verified files can be removed from the card.</p>{/if}
    {#if result}<p role="status" class="muted">{result}</p>{/if}
    <label class="muted small fixture"><input type="checkbox" bind:checked={simulateVerified} /> Fixture: pretend every photo is verified</label>
  </div>
</section>

<dialog bind:this={dialog} role="alertdialog" aria-labelledby="dt" aria-describedby="dd">
  <h1 id="dt">Delete {plan.files} files ({gb(plan.bytes)}) from {plan.card}?</h1>
  <div id="dd">
    <p>Only files in plan <code>{plan.plan_id}</code> are removed, and each one has a verified copy. The card is not formatted.</p>
    <fieldset>
      <legend>Back up rejected photos before deleting? ({plan.rejects} rejected)</legend>
      <label><input type="radio" bind:group={backupRejects} value="yes" /> Yes, back them up to <code>rejects/</code> first</label>
      <label><input type="radio" bind:group={backupRejects} value="no" /> No, delete them</label>
    </fieldset>
    <p class="warning warn"><Icon name="warning" /> After this, {plan.only_copy_remotes[0]} will be the only full copy. <button class="link">Keep a local copy instead</button></p>
  </div>
  <div class="row">
    <!-- svelte-ignore a11y_autofocus -->
    <button class="btn" autofocus onclick={close}>Cancel</button>
    <button class="btn danger" onclick={confirmDelete}><Icon name="trash" /> Delete {plan.files} files</button>
  </div>
</dialog>

<style>
  .wrap { max-width: 760px; margin: 0 auto; }
  .check { list-style: none; padding: 0; display: grid; gap: 8px; }
  .check li { display: flex; gap: 8px; align-items: center; }
  .danger-outline { color: var(--rf-danger); }
  .small { font-size: 12px; } .fixture { display: flex; gap: 6px; margin-top: 24px; }
  dialog { background: var(--rf-surface); color: var(--rf-text); border: 1px solid var(--rf-line); border-radius: 10px; padding: 24px; max-width: 560px; }
  dialog::backdrop { background: rgb(0 0 0 / .6); }
  fieldset { border: 1px solid var(--rf-line); border-radius: 6px; display: grid; gap: 6px; margin: 12px 0; }
  .warn { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .link { background: none; border: 0; color: var(--rf-text); text-decoration: underline; cursor: pointer; padding: 0; }
  .row { display: flex; justify-content: space-between; margin-top: 16px; }
</style>
