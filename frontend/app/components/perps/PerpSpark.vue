<script setup lang="ts">
import { computed, useId } from 'vue';

/** Tiny 24h line: green when the day is up, red when down. */
const props = withDefaults(defineProps<{ closes: number[]; up: boolean; height?: number; fill?: boolean }>(), {
  height: 56,
  fill: true,
});
const W = 220;
const gid = `ps-${useId()}`;
const d = computed(() => {
  const c = props.closes;
  if (c.length < 2) return { line: '', area: '' };
  const min = Math.min(...c);
  const max = Math.max(...c);
  const span = max - min || 1;
  const H = props.height;
  const pts = c.map((v, i) => [(i / (c.length - 1)) * W, H - 3 - ((v - min) / span) * (H - 6)] as const);
  const line = pts.map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(1)},${y.toFixed(1)}`).join(' ');
  return { line, area: `${line} L${W},${H} L0,${H} Z` };
});
const color = computed(() => (props.up ? '#22c55e' : '#ef4444'));
</script>

<template>
  <svg class="spark" :viewBox="`0 0 ${W} ${height}`" :style="{ height: `${height}px` }" preserveAspectRatio="none" aria-hidden="true">
    <defs>
      <linearGradient :id="gid" x1="0" x2="0" y1="0" y2="1">
        <stop offset="0" :stop-color="color" stop-opacity="0.22" />
        <stop offset="1" :stop-color="color" stop-opacity="0" />
      </linearGradient>
    </defs>
    <path v-if="fill && d.area" :d="d.area" :fill="`url(#${gid})`" />
    <path v-if="d.line" :d="d.line" fill="none" :stroke="color" stroke-width="1.8" vector-effect="non-scaling-stroke" />
  </svg>
</template>

<style scoped>
.spark {
  width: 100%;
  display: block;
}
</style>
