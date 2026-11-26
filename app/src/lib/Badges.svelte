<script lang="ts">
  import Icon from './Icon.svelte';
  import { cullBadge, pipelineBadge } from './badges';
  import type { Photo } from './core';
  let { photo, compact = false }: { photo: Photo; compact?: boolean } = $props();
  const c = $derived(cullBadge(photo));
  const p = $derived(pipelineBadge(photo));
</script>

<div class="badges">
  <span class="slot">
    {#if c}<span class="badge {c.tone}" title={c.text}><Icon name={c.icon} size={13} /><span aria-label={c.text}>{compact && c.short ? c.short : c.text}</span></span>{/if}
  </span>
  <span class="badge {p.tone}" title={p.text}><Icon name={p.icon} size={13} /><span aria-label={p.text}>{compact && p.short ? p.short : p.text}</span></span>
</div>

<style>
  .badges { display: flex; justify-content: space-between; gap: 4px; min-height: 22px; }
  .slot { display: contents; }
  .badge {
    display: inline-flex; align-items: center; gap: 4px; padding: 2px 6px; border-radius: 4px;
    background: var(--rf-bg); border: 1px solid var(--rf-line); font-size: 12px; white-space: nowrap;
  }
  .success { color: var(--rf-success); } .danger { color: var(--rf-danger); } .warning { color: var(--rf-warning); }
  .info { color: var(--rf-info); } .muted { color: var(--rf-muted); }
</style>
