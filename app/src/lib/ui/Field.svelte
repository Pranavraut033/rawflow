<script lang="ts">
  import type { Snippet } from 'svelte';
  // Label above control; hint below. Wraps any input/select/range.
  let { label, hint, value, children }: { label: string; hint?: string; value?: string; children: Snippet } = $props();
</script>

<label class="grid gap-1">
  <span class="flex justify-between text-xs font-semibold"><span>{label}</span>{#if value}<span class="text-muted tabular-nums font-normal">{value}</span>{/if}</span>
  {@render children()}
  {#if hint}<span class="text-muted text-xs">{hint}</span>{/if}
</label>
