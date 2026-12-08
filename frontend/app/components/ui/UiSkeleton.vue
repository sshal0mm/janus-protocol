<script setup lang="ts">
withDefaults(
  defineProps<{
    width?: string;
    height?: string;
    radius?: string;
  }>(),
  {
    width: '100%',
    height: '14px',
    radius: '6px',
  },
);
</script>

<template>
  <div
    class="jn-skeleton"
    :style="{ width, height, borderRadius: radius }"
    aria-hidden="true"
  />
</template>
