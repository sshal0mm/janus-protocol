<script setup lang="ts">
import { computed, ref } from 'vue';
import { venueMeta } from '../../composables/usePredictionMarkets';

/** Official venue mark (served by the venue, like event images), with a lettermark fallback. */
const props = withDefaults(defineProps<{ venue?: string | null; size?: number; withName?: boolean }>(), {
  venue: 'jupiter_prediction',
  size: 16,
  withName: false,
});
const meta = computed(() => venueMeta(props.venue));
const failed = ref(false);
</script>

<template>
  <span class="venue-logo" :title="meta.name">
    <img
      v-if="!failed"
      :src="meta.logo"
      :alt="withName ? '' : meta.name"
      :width="size"
      :height="size"
      loading="lazy"
      decoding="async"
      referrerpolicy="no-referrer"
      @error="failed = true"
    />
    <i v-else class="venue-fallback" :style="{ width: `${size}px`, height: `${size}px`, fontSize: `${Math.round(size * 0.55)}px` }">
      {{ meta.short.charAt(0) }}
    </i>
    <span v-if="withName" class="venue-name">{{ meta.short }}</span>
  </span>
</template>

<style scoped>
.venue-logo {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
  vertical-align: middle;
}
.venue-logo img {
  border-radius: 50%;
  display: block;
}
.venue-fallback {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 50%;
  background: var(--jn-brand-tint);
  color: var(--jn-brand-text);
  font-style: normal;
  font-weight: 700;
}
.venue-name {
  font-weight: 600;
}
</style>
