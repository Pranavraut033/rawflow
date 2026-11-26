<script lang="ts" module>
  let lastPressed: Element | null = null;
  if (typeof document !== 'undefined')
    document.addEventListener('pointerdown', (e) => { lastPressed = (e.target as Element).closest('button, [tabindex]'); }, true);
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  // Native <dialog>: showModal() traps focus and Esc closes. Focus returns to the opener.
  // For destructive prompts put `autofocus` on Cancel (the least destructive action).
  let { open = $bindable(false), title, alert = false, children, footer }:
    { open?: boolean; title: string; alert?: boolean; children: Snippet; footer: Snippet } = $props();
  let el: HTMLDialogElement;
  let opener: Element | null = null;
  $effect(() => {
    // WebKit (macOS webview) doesn't focus a button on click, so fall back to the last pressed control.
    if (open && !el.open) { opener = document.activeElement !== document.body ? document.activeElement : lastPressed; el.showModal(); }
    if (!open && el.open) el.close();
  });
  function closed() { open = false; (opener as HTMLElement | null)?.focus(); }
</script>

<dialog bind:this={el} onclose={closed} role={alert ? 'alertdialog' : 'dialog'} aria-labelledby="dlg-title"
  class="m-auto w-[520px] max-w-[calc(100vw-32px)] rounded-lg border border-line bg-surface p-6 text-fg shadow-modal backdrop:bg-scrim">
  <h2 id="dlg-title" class="text-lg font-semibold">{title}</h2>
  <div class="mt-3 space-y-3">{@render children()}</div>
  <footer class="mt-6 flex justify-between gap-2">{@render footer()}</footer>
</dialog>
