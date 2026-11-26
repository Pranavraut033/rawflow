<script lang="ts">
  import Icon from '../Icon.svelte';
  // A header count that doubles as a filter (toggle button with aria-pressed).
  let { icon, label, count, pressed = false, onclick }:
    { icon: string; label: string; count: string | number; pressed?: boolean; onclick?: () => void } = $props();
</script>

<button type="button" aria-pressed={pressed} {onclick}
  class="inline-flex h-7 items-center gap-1.5 rounded-full border px-3 text-xs transition-colors
    border-line bg-bg text-fg hover:bg-surface
    aria-pressed:bg-accent aria-pressed:text-accent-fg aria-pressed:border-accent">
  <Icon name={icon} size={13} />{label}<span class="tabular-nums font-semibold">{count}</span>
</button>
