<script lang="ts">
  // Placeholder "photo" until `rawflow render` is wired: a scene-coloured gradient with the file name.
  // The gradient is photo content; the frame around it stays on --rf-photo-surround.
  import type { Photo } from './core';
  let { photo, big = false }: { photo: Photo; big?: boolean } = $props();
  const G: Record<string, string> = {
    sunset: '#f6a04d, #c0453a 55%, #2b1d3a', night_city: '#0b1530, #2a3a7a 60%, #f2c14e', landscape: '#8ec5ff, #6aa36b 60%, #3f5d2f',
    people: '#d9a88a, #8c5a45 60%, #3b2a24', street: '#9aa0a6, #5f6368 60%, #2f3133', indoor: '#e8d8b8, #b08c5a 60%, #5a4632',
    beach: '#bfe7ff, #f2e3b3 60%, #d8c27a', forest: '#5c8a4a, #2f5a33 60%, #16301b',
  };
  const bg = $derived(`linear-gradient(160deg, ${G[photo.scene ?? 'street'] ?? G.street})`);
  const blurred = $derived(photo.suggestWhy === 'blurry');
</script>

<div class="ph" class:big role="img" aria-label="{photo.id}{photo.scene ? `, ${photo.scene.replace('_', ' ')}` : ''}">
  <div class="fill" class:blurred style:background={bg}></div>
</div>

<style>
  .ph { aspect-ratio: 3 / 2; width: 100%; overflow: hidden; border-radius: 2px; }
  .ph.big { width: auto; height: 100%; max-width: 100%; margin: auto; }
  .fill { width: 100%; height: 100%; }
  .blurred { filter: blur(3px); transform: scale(1.06); }
</style>
