<script lang="ts">
  import { onMount } from 'svelte';
  import { loadShoot } from '$lib/core';
  import { isTauri } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { STEPS, ui, undo } from '$lib/app.svelte';
  import { checkMenu, savedAppearance, setAppearance, type Appearance } from '$lib/theme';
  import { Button, EmptyState, inputCls } from '$lib/ui';
  import Icon from '$lib/Icon.svelte';
  import StepBar from '$lib/StepBar.svelte';
  import Import from '../screens/Import.svelte';
  import Cull from '../screens/Cull.svelte';
  import Backup from '../screens/Backup.svelte';
  import Edit from '../screens/Edit.svelte';
  import Export from '../screens/Export.svelte';
  import FreeCard from '../screens/FreeCard.svelte';

  let appearance = $state<Appearance>(savedAppearance());
  let error = $state('');
  const load = () => { error = ''; loadShoot().then((s) => { ui.shoot = s; }).catch((e) => (error = String(e))); };
  onMount(load);

  // Native menu (src-tauri/src/lib.rs) sends its item id here. Absent in a plain browser.
  // Release builds: no webview reload (⌘R/Ctrl+R/F5) or Back/Reload context menu.
  // Text fields and .selectable text keep their menu for copy/paste.
  onMount(() => {
    if (import.meta.env.DEV || !isTauri()) return;
    const menu = (e: MouseEvent) => { if (!(e.target as Element).closest('input, textarea, .selectable')) e.preventDefault(); };
    const key = (e: KeyboardEvent) => { if (e.key === 'F5' || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'r')) e.preventDefault(); };
    addEventListener('contextmenu', menu); addEventListener('keydown', key);
    return () => { removeEventListener('contextmenu', menu); removeEventListener('keydown', key); };
  });

  onMount(() => {
    if (!isTauri()) return;
    checkMenu(appearance);
    const off = listen<string>('menu', ({ payload: id }) => {
      const [kind, arg] = id.split(':');
      if (kind === 'undo') {
        // Text fields keep their own undo.
        const el = document.activeElement;
        if (el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && el.type === 'text')) document.execCommand('undo');
        else undo();
      } else if (kind === 'step') ui.step = STEPS[Number(arg)];
      else if (kind === 'appearance') setAppearance((appearance = arg as Appearance));
    });
    return () => { off.then((f) => f()); };
  });
  $effect(() => { if (ui.toast) { const t = setTimeout(() => (ui.toast = ''), 6000); return () => clearTimeout(t); } });
  const SCREENS = { Import, Cull, 'Back up': Backup, Edit, Export, 'Free SD card': FreeCard };
  const Screen = $derived(SCREENS[ui.step]);
</script>

<div class="grid h-full grid-rows-[auto_1fr]">
  <header data-tauri-drag-region class="flex h-12 items-center gap-6 border-b border-line bg-bg px-4">
    <span data-tauri-drag-region class="text-base font-semibold tracking-wide">rawflow</span>
    <div data-tauri-drag-region class="flex flex-1 justify-center"><StepBar /></div>
    <label class="flex items-center gap-2 text-xs">
      <span class="text-muted">Appearance</span>
      <select class="{inputCls} h-7 w-auto" value={appearance}
        onchange={(e) => setAppearance((appearance = e.currentTarget.value as Appearance))}>
        <option value="system">System</option><option value="light">Light</option>
        <option value="dark">Dark</option><option value="high-contrast">High contrast</option>
      </select>
    </label>
  </header>

  <main class="min-h-0 overflow-auto p-5" data-overscroll>
    {#if error}
      <div role="alert"><EmptyState icon="warning" title="Couldn't load this shoot" body={error}>
        {#snippet action()}<Button variant="primary" onclick={load}>Try again</Button>{/snippet}
      </EmptyState></div>
    {:else if !ui.shoot}
      <div class="grid grid-cols-[repeat(auto-fill,minmax(200px,1fr))] gap-3" aria-busy="true" aria-label="Loading shoot">
        {#each Array(12) as _}<div class="aspect-[3/2] animate-pulse rounded-md bg-surface motion-reduce:animate-none"></div>{/each}
      </div>
    {:else}
      <Screen />
    {/if}
  </main>
</div>

<!-- Undo lives here and in the action's own screen; the toast is never the only place for it. -->
<div role="status" aria-live="polite" class="pointer-events-none fixed inset-x-0 bottom-5 flex justify-center">
  {#if ui.toast}
    <div class="pointer-events-auto flex items-center gap-3 rounded-lg border border-line bg-surface py-1.5 pl-4 pr-1.5 shadow-raised">
      <span>{ui.toast}</span>
      {#if ui.undo.length && !ui.toast.startsWith('Undone')}<Button size="sm" onclick={undo}><Icon name="undo" size={13} /> Undo</Button>{/if}
    </div>
  {/if}
</div>
