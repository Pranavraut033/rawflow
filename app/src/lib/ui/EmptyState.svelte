<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';
  // Says why it's empty and offers the next action.
  let { icon = 'check', title, body, action }: { icon?: string; title: string; body?: string; action?: Snippet } = $props();
</script>

<div class="grid justify-items-center gap-2 rounded-lg border border-dashed border-line px-6 py-12 text-center">
  <span class="text-muted"><Icon name={icon} size={28} /></span>
  <p class="text-base font-semibold">{title}</p>
  {#if body}<p class="text-muted max-w-md">{body}</p>{/if}
  {#if action}<div class="mt-2">{@render action()}</div>{/if}
</div>
