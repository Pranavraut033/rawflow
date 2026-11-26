<script lang="ts">
  import Icon from './Icon.svelte';
  import { ui, STEPS, type Step } from './app.svelte';
  // Toolbar pattern: one tab stop, ←/→ move between steps (roving tabindex), Enter/Space activates.
  let btns: HTMLButtonElement[] = $state([]);
  const cur = $derived(STEPS.indexOf(ui.step));
  function key(e: KeyboardEvent, i: number) {
    const n = e.key === 'ArrowRight' ? i + 1 : e.key === 'ArrowLeft' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? STEPS.length - 1 : -1;
    if (n < 0 || n >= STEPS.length) return;
    e.preventDefault();
    btns[n].focus();
  }
  let focusIdx = $state(0);
  $effect(() => { focusIdx = cur; });
</script>

<div aria-label="Workflow steps" class="flex items-center gap-1" role="toolbar">
  {#each STEPS as s, i}
    {#if i}<span class="text-muted" aria-hidden="true"><Icon name="arrow" size={12} /></span>{/if}
    <button bind:this={btns[i]} type="button" tabindex={i === focusIdx ? 0 : -1}
      aria-current={ui.step === s ? 'step' : undefined}
      onfocus={() => (focusIdx = i)} onkeydown={(e) => key(e, i)} onclick={() => (ui.step = s as Step)}
      class="inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-sm transition-colors
        {ui.step === s ? 'bg-accent text-accent-fg font-semibold' : i < cur ? 'text-fg hover:bg-surface' : 'text-muted hover:bg-surface hover:text-fg'}">
      {#if i < cur}<Icon name="check" size={12} /><span class="sr-only">done:</span>{/if}{s}
    </button>
  {/each}
</div>
