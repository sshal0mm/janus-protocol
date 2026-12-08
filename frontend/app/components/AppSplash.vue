<script setup lang="ts">
import { onMounted, ref } from 'vue';
import JanusWordmark from './JanusWordmark.vue';

const visible = ref(true);

// The boot screen (spa-loading-template.html) already covers the time before JS runs, so the
// splash leaves as soon as the app mounts: no hold, just a short fade.
onMounted(() => {
  visible.value = false;
});
</script>

<template>
  <Transition name="jn-splash-fade">
    <div
      v-if="visible"
      class="jn-splash"
      role="status"
      aria-live="polite"
      aria-busy="true"
      aria-label="Loading Janus"
    >
      <div class="jn-splash-inner">
        <JanusWordmark :height="44" />
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.jn-splash {
  position: fixed;
  inset: 0;
  z-index: 9998;
  display: flex;
  align-items: center;
  justify-content: center;
  background: #000000;
}

.jn-splash-inner {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
}

.jn-splash-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--jn-text-muted);
}

.jn-splash-fade-leave-active {
  transition: opacity 100ms ease-out;
}

.jn-splash-fade-leave-to {
  opacity: 0;
}
</style>
