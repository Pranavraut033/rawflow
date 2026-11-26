<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';
  import { cn } from './cn';
  type Tone = 'neutral' | 'muted' | 'info' | 'success' | 'warning' | 'danger';
  let { tone = 'neutral', icon, label, class: cls = '', children }:
    { tone?: Tone; icon?: string; label?: string; class?: string; children?: Snippet } = $props();
  const T: Record<Tone, string> = {
    neutral: 'text-fg', muted: 'text-muted', info: 'text-info', success: 'text-success', warning: 'text-warning', danger: 'text-danger',
  };
</script>

<!-- Status = icon + text on a solid bg chip, never colour alone or text straight on a photo. -->
<span class={cn('inline-flex items-center gap-1 h-5 px-1.5 rounded-sm border border-line bg-bg text-xs whitespace-nowrap', T[tone], cls)} title={label}>
  {#if icon}<Icon name={icon} size={12} />{/if}
  {#if children}{@render children()}{/if}
</span>
