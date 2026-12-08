<script setup lang="ts">
/** Janus wordmark: capital J, heavy, tight, in the brand purple gradient. */
withDefaults(defineProps<{ height?: number }>(), { height: 30 });
</script>

<template>
  <span class="wm" :style="{ fontSize: `${height}px` }" aria-hidden="true">
    Janus
  </span>
</template>

<style scoped>
.wm {
  font-family: var(--jn-font-sans);
  font-weight: 800;
  letter-spacing: -0.045em;
  line-height: 1;
  color: #a78bfa;
  background: linear-gradient(180deg, #c4b5fd 0%, #8b5cf6 100%);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
  user-select: none;
  white-space: nowrap;
  padding-bottom: 0.08em;
}
</style>
