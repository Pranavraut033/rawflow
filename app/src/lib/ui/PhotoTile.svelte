<script lang="ts">
  import type { Snippet } from 'svelte';
  import Badges from '../Badges.svelte';
  import PhotoView from '../Photo.svelte';
  import type { Photo } from '../core';
  import { cn } from './cn';
  // Grid/filmstrip item: two badge slots, the photo on neutral surround, a caption.
  let { photo, selected = false, onclick, caption, class: cls = '', role = undefined, tabindex = undefined }:
    { photo: Photo; selected?: boolean; onclick?: (e: MouseEvent) => void; caption?: Snippet; class?: string;
      role?: string; tabindex?: number } = $props();
</script>

<button type="button" {onclick} {role} {tabindex} aria-pressed={role ? undefined : selected} aria-selected={role ? selected : undefined}
  class={cn('grid min-w-0 content-start gap-1.5 rounded-md border bg-surface p-1.5 text-left transition-colors hover:bg-bg',
    selected ? 'border-fg outline-1 outline-fg' : 'border-line', cls)}>
  <Badges {photo} compact />
  <div class="bg-surround rounded-sm p-1.5"><PhotoView {photo} /></div>
  <div class="px-0.5 text-xs">
    {#if caption}{@render caption()}{:else}<span class="text-muted font-mono">{photo.id}</span>{/if}
  </div>
</button>
