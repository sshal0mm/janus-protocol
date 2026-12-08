<script setup lang="ts">
/**
 * An outcome's name, with price-direction arrows coloured: ↑ green (above), ↓ red (below).
 * Used wherever outcome names show, so "↓ 40,000" reads the same everywhere.
 */
import { computed } from 'vue';

const props = defineProps<{ text?: string | null }>();
const parts = computed(() =>
  String(props.text ?? '')
    .split(/([↑↓▲▼])/)
    .filter((p) => p !== '')
    .map((p) => ({ p, dir: p === '↑' || p === '▲' ? 'up' : p === '↓' || p === '▼' ? 'down' : '' })),
);
</script>

<template>
  <template v-for="(x, i) in parts" :key="i"><span v-if="x.dir" :class="['oc-arrow', x.dir]">{{ x.p }}</span><template v-else>{{ x.p }}</template></template>
</template>

<style>
.oc-arrow.up {
  color: #22c55e;
}
.oc-arrow.down {
  color: #ef4444;
}
</style>
