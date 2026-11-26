<script lang="ts">
  import type { Snippet } from 'svelte';
  // Screen frame: content left, Panel right. The main action always lives in the Panel footer.
  let { children, panel }: { children: Snippet; panel?: Snippet } = $props();
</script>

<div class="grid h-full min-h-0 grid-cols-[minmax(0,1fr)_320px] gap-4">
  <div class="min-h-0 min-w-0">{@render children()}</div>
  {#if panel}{@render panel()}{/if}
</div>
