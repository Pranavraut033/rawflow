<script lang="ts">
  // Placeholder "photo" until `rawflow render` is wired: a scene-coloured gradient with the file name.
  // The gradient is photo content; the frame around it stays on --rf-photo-surround.
  import type { Photo } from './core';
  let { photo, big = false, look, strength = 1 }: { photo: Photo; big?: boolean; look?: string; strength?: number } = $props();
  const G: Record<string, string> = {
    sunset: '#f6a04d, #c0453a 55%, #2b1d3a', night_city: '#0b1530, #2a3a7a 60%, #f2c14e', landscape: '#8ec5ff, #6aa36b 60%, #3f5d2f',
    people: '#d9a88a, #8c5a45 60%, #3b2a24', street: '#9aa0a6, #5f6368 60%, #2f3133', indoor: '#e8d8b8, #b08c5a 60%, #5a4632',
    beach: '#bfe7ff, #f2e3b3 60%, #d8c27a', forest: '#5c8a4a, #2f5a33 60%, #16301b',
  };
  // ponytail: CSS-filter stand-in per preset, scaled by strength, until `render --preset` gives real previews.
  // Deltas at 100 %: [saturate, contrast, brightness, sepia, grayscale, hue-rotate°].
  const L: Record<string, number[]> = {
    'clean-bright': [0.1, 0, 0.12, 0, 0, 0], 'cool-negative': [-0.2, 0.05, 0, 0, 0, -12], 'faded-retro': [-0.35, -0.25, 0.05, 0.3, 0, 0],
    'film-grain-mono': [0, 0.15, 0, 0, 1, 0], 'film-soft-negative': [-0.2, -0.15, 0.05, 0.1, 0, 0], 'film-vivid-slide': [0.5, 0.2, 0, 0, 0, 0],
    'golden-hour-boost': [0.25, 0.05, 0.05, 0.25, 0, -8], 'mono-classic': [0, 0.05, 0, 0, 1, 0], 'mono-hicon-street': [0, 0.45, -0.05, 0, 1, 0],
    'moody-dark': [-0.2, 0.2, -0.25, 0, 0, 0], 'muted-slide': [-0.4, -0.05, 0, 0, 0, 0], 'neon-coast': [0.6, 0.1, 0, 0, 0, 20],
    'night-city': [0.2, 0.15, -0.1, 0, 0, -15], 'street-mono-landscape': [0, 0.25, 0.05, 0, 1, 0], 'street-mono-standard': [0, 0.15, 0, 0, 1, 0],
    'teal-amber': [0.2, 0.1, 0, 0.15, 0, -18], 'true-natural': [0, 0, 0, 0, 0, 0], 'vivid-landscape': [0.45, 0.1, 0.03, 0, 0, 0],
    'warm-negative-400': [0.05, -0.05, 0.04, 0.3, 0, 0],
  };
  const bg = $derived(`linear-gradient(160deg, ${G[photo.scene ?? 'street'] ?? G.street})`);
  const blurred = $derived(photo.suggestWhy === 'blurry');
  const filter = $derived.by(() => {
    const f: string[] = [];
    const d = look ? L[look] : undefined;
    if (d) {
      const [sa, co, br, se, gr, hu] = d.map((v) => v * strength);
      f.push(`saturate(${1 + sa}) contrast(${1 + co}) brightness(${1 + br}) sepia(${Math.min(se, 1)}) grayscale(${Math.min(gr, 1)}) hue-rotate(${hu}deg)`);
    }
    if (blurred) f.push('blur(3px)');
    return f.join(' ') || undefined;
  });
</script>

<div class="ph" class:big role="img" aria-label="{photo.id}{photo.scene ? `, ${photo.scene.replace('_', ' ')}` : ''}">
  <div class="fill" class:blurred style:background={bg} style:filter={filter}></div>
</div>

<style>
  .ph { aspect-ratio: 3 / 2; width: 100%; overflow: hidden; border-radius: 2px; }
  .ph.big { width: auto; height: 100%; max-width: 100%; margin: auto; }
  .fill { width: 100%; height: 100%; }
  .blurred { transform: scale(1.06); }
</style>
