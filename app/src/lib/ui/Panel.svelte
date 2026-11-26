<script lang="ts">
  import type { Snippet } from 'svelte';
  // Right-hand panel: title (+ head), scrolling body, footer with the view's one primary action.
  let { title, subtitle, head, children, footer }:
    { title: string; subtitle?: string; head?: Snippet; children?: Snippet; footer?: Snippet } = $props();
</script>

<aside class="grid min-h-0 grid-rows-[auto_minmax(0,1fr)_auto] rounded-lg border border-line bg-surface" aria-label={title}>
  <div class="grid gap-3 border-b border-line p-4">
    <div>
      <h2 class="text-base font-semibold">{title}</h2>
      {#if subtitle}<p class="text-muted mt-0.5 text-xs">{subtitle}</p>{/if}
    </div>
    {#if head}{@render head()}{/if}
  </div>
  <div class="min-h-0 overflow-auto p-4" data-overscroll>{#if children}{@render children()}{/if}</div>
  {#if footer}<div class="grid gap-2 border-t border-line p-4">{@render footer()}</div>{/if}
</aside>
