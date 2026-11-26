<script lang="ts">
  import { Badge } from './ui';
  import { cullBadge, pipelineBadge } from './badges';
  import type { Photo } from './core';
  let { photo, compact = false }: { photo: Photo; compact?: boolean } = $props();
  const c = $derived(cullBadge(photo));
  const p = $derived(pipelineBadge(photo));
  const t = (b: { text: string; short?: string }) => (compact && b.short ? b.short : b.text);
</script>

<!-- Two fixed slots: cull (left, may be empty) and pipeline (right). -->
<div class="flex min-h-5 min-w-0 flex-wrap items-center justify-between gap-1">
  {#if c}<Badge tone={c.tone} icon={c.icon} label={c.text}>{t(c)}</Badge>{:else}<span></span>{/if}
  <Badge tone={p.tone} icon={p.icon} label={p.text}>{t(p)}</Badge>
</div>
