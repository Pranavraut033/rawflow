<script lang="ts">
  import { onMount } from 'svelte';
  import { loadShoot } from '$lib/core';
  import { ui, STEPS, undo } from '$lib/app.svelte';
  import { savedAppearance, setAppearance, type Appearance } from '$lib/theme';
  import Icon from '$lib/Icon.svelte';
  import Import from '../screens/Import.svelte';
  import Cull from '../screens/Cull.svelte';
  import Backup from '../screens/Backup.svelte';
  import Edit from '../screens/Edit.svelte';
  import Export from '../screens/Export.svelte';
  import FreeCard from '../screens/FreeCard.svelte';

  let appearance = $state<Appearance>(savedAppearance());
  let error = $state('');
  onMount(() => loadShoot().then((s) => (ui.shoot = s)).catch((e) => (error = String(e))));
  $effect(() => { if (ui.toast) { const t = setTimeout(() => (ui.toast = ''), 4000); return () => clearTimeout(t); } });
  const SCREENS = { Import, Cull, 'Back up': Backup, Edit, Export, 'Free SD card': FreeCard };
  const Screen = $derived(SCREENS[ui.step]);
</script>

<header>
  <strong class="brand">rawflow</strong>
  <nav aria-label="Workflow steps">
    {#each STEPS as s, i}
      {#if i}<span class="muted" aria-hidden="true"><Icon name="arrow" size={14} /></span>{/if}
      <button class="step" aria-current={ui.step === s ? 'step' : undefined} onclick={() => (ui.step = s)}>{s}</button>
    {/each}
  </nav>
  <label class="appearance">
    <span class="muted">Appearance</span>
    <select value={appearance} onchange={(e) => setAppearance((appearance = e.currentTarget.value as Appearance))}>
      <option value="system">System</option><option value="light">Light</option>
      <option value="dark">Dark</option><option value="high-contrast">High contrast</option>
    </select>
  </label>
</header>

<main>
  {#if error}<p class="danger" role="alert">Could not load the shoot: {error}</p>
  {:else if !ui.shoot}<p class="muted">Loading…</p>
  {:else}<Screen />{/if}
</main>

<div class="toast" role="status" aria-live="polite">
  {#if ui.toast}
    <span>{ui.toast}</span>
    {#if ui.undo.length && !ui.toast.startsWith('Undone')}<button class="btn" onclick={undo}><Icon name="undo" /> Undo</button>{/if}
  {/if}
</div>

<style>
  header {
    display: flex; align-items: center; gap: 24px; padding: 10px 20px; border-bottom: 1px solid var(--rf-line);
    background: var(--rf-bg); position: sticky; top: 0; z-index: 5;
  }
  .brand { font-size: 16px; letter-spacing: .02em; }
  nav { display: flex; align-items: center; gap: 6px; margin: 0 auto; }
  .step { background: none; border: 0; padding: 6px 10px; border-radius: 6px; cursor: pointer; color: var(--rf-muted); }
  .step:hover { color: var(--rf-text); }
  .step[aria-current='step'] { background: var(--rf-accent); color: var(--rf-on-accent); font-weight: 600; }
  .appearance { display: flex; gap: 8px; align-items: center; font-size: 13px; }
  select { background: var(--rf-surface); border: 1px solid var(--rf-line); border-radius: 6px; padding: 4px 6px; }
  main { padding: 20px; }
  .toast:not(:empty) {
    position: fixed; bottom: 20px; left: 50%; transform: translateX(-50%); display: flex; gap: 12px; align-items: center;
    background: var(--rf-surface); border: 1px solid var(--rf-line); padding: 8px 8px 8px 16px; border-radius: 8px;
    box-shadow: 0 6px 24px rgb(0 0 0 / .35);
  }
</style>
