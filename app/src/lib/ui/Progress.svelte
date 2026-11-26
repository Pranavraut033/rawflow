<script lang="ts">
  // Counts, never a bare percentage. Failures are part of the label.
  let { done, total, failed = 0, unit = 'photos', detail = '' }:
    { done: number; total: number; failed?: number; unit?: string; detail?: string } = $props();
  const text = $derived(`${done} of ${total} ${unit}, ${failed} failed`);
</script>

<div class="space-y-2">
  <div class="flex items-baseline justify-between gap-4">
    <p class="text-base font-semibold tabular-nums">{done}/{total} {unit}
      {#if failed}<span class="text-danger"> · {failed} failed</span>{/if}</p>
    {#if detail}<p class="text-muted tabular-nums">{detail}</p>{/if}
  </div>
  <div class="h-2 overflow-hidden rounded-full border border-line bg-bg" role="progressbar"
    aria-valuemin={0} aria-valuemax={total} aria-valuenow={done} aria-valuetext={text}>
    <div class="h-full bg-accent" style:width="{total ? (100 * done) / total : 0}%"></div>
  </div>
</div>
