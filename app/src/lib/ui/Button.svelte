<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { cn } from './cn';
  type Props = HTMLButtonAttributes & {
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger';
    size?: 'sm' | 'md' | 'icon';
    children: Snippet;
  };
  let { variant = 'secondary', size = 'md', class: cls = '', children, ...rest }: Props = $props();
  const extra = $derived(typeof cls === 'string' ? cls : '');
  const V = {
    primary: 'bg-accent text-accent-fg border-accent font-semibold hover:brightness-110 active:brightness-95',
    secondary: 'bg-surface text-fg border-line hover:bg-bg active:bg-surface',
    ghost: 'bg-transparent text-fg border-transparent hover:bg-surface',
    danger: 'bg-danger-button text-danger-fg border-danger-button font-semibold hover:brightness-110 active:brightness-95',
  };
  const S = { sm: 'h-7 px-2.5 text-xs gap-1', md: 'h-8 px-3.5 text-sm gap-1.5', icon: 'size-8 justify-center' };
</script>

<!-- Disabled keeps its label readable (muted ≥ 4.5:1) and drops the fill so it can't look primary. -->
<button
  type="button"
  class={cn('inline-flex items-center rounded-md border whitespace-nowrap transition-colors',
    'disabled:bg-surface disabled:text-muted disabled:border-line disabled:hover:brightness-100',
    V[variant], S[size], extra)}
  {...rest}>{@render children()}</button>
