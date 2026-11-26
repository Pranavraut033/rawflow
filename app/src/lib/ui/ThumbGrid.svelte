<script lang="ts">
  import type { ComponentProps } from 'svelte';
  import PhotoView from '../Photo.svelte';
  import Badge from './Badge.svelte';
  import type { Photo } from '../core';
  // Read-only grid of photos on the neutral surround, with an optional status chip per photo.
  type Chip = { tone: ComponentProps<typeof Badge>['tone']; icon: string; text: string } | null;
  let { photos, label, looks = false, chip = () => null }:
    { photos: Photo[]; label: string; looks?: boolean; chip?: (p: Photo) => Chip } = $props();
</script>

<ul class="grid grid-cols-[repeat(auto-fill,minmax(140px,1fr))] gap-2" aria-label={label}>
  {#each photos as p (p.id)}
    {@const c = chip(p)}
    <li class="grid gap-1">
      <div class="bg-surround relative rounded-sm p-1">
        <PhotoView photo={p} look={looks ? p.preset : undefined} strength={p.strength} />
        {#if c}<Badge tone={c.tone} icon={c.icon} class="absolute left-2 top-2">{c.text}</Badge>{/if}
      </div>
      <span class="text-muted font-mono text-xs">{p.id}</span>
    </li>
  {/each}
</ul>
