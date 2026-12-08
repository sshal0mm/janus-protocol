<script setup lang="ts">
import { computed, ref } from 'vue';
import { perpLogo, type PhoenixMarket } from '../../composables/usePhoenixPerps';

/** Market logo via our proxy, with a coloured lettermark if it fails to load. */
const props = withDefaults(defineProps<{ market: Pick<PhoenixMarket, 'logo' | 'symbol' | 'color'> | null; size?: number; radius?: number }>(), {
  size: 36,
  radius: 10,
});
const failed = ref(false);
const src = computed(() => (failed.value ? null : perpLogo(props.market)));
</script>

<template>
  <img
    v-if="src"
    :src="src"
    alt=""
    class="plogo"
    :style="{ width: `${size}px`, height: `${size}px`, borderRadius: `${radius}px` }"
    loading="lazy"
    @error="failed = true"
  />
  <span
    v-else
    class="plogo plogo-fb"
    :style="{ width: `${size}px`, height: `${size}px`, borderRadius: `${radius}px`, background: market?.color || 'var(--jn-brand-tint)', fontSize: `${Math.round(size * 0.42)}px` }"
  >{{ (market?.symbol || '?').replace(/^k/, '').slice(0, 1) }}</span>
</template>

<style scoped>
.plogo {
  flex-shrink: 0;
  object-fit: cover;
  display: inline-flex;
}
.plogo-fb {
  align-items: center;
  justify-content: center;
  color: #fff;
  font-weight: 700;
}
</style>
