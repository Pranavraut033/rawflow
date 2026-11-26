<script lang="ts">
  import { applyTheme, savedAppearance, followSystem } from '$lib/theme';
  import '$lib/global.css';
  let { children } = $props();
  applyTheme(savedAppearance()); // before the first paint of the page
  followSystem();
</script>

{@render children()}
