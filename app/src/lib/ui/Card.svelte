<script lang="ts">
  import type { Snippet } from 'svelte';
  import { cn } from './cn';
  let { title, subtitle, actions, class: cls = '', children }:
    { title?: string; subtitle?: string; actions?: Snippet; class?: string; children?: Snippet } = $props();
</script>

<section class={cn('rounded-lg border border-line bg-surface p-4', cls)}>
  {#if title || actions}
    <header class="mb-3 flex items-start justify-between gap-4">
      <div>
        {#if title}<h2 class="text-base font-semibold">{title}</h2>{/if}
        {#if subtitle}<p class="text-muted mt-0.5">{subtitle}</p>{/if}
      </div>
      {#if actions}<div class="flex gap-2">{@render actions()}</div>{/if}
    </header>
  {/if}
  {#if children}{@render children()}{/if}
</section>
