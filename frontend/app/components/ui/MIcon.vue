<script setup lang="ts">
/**
 * Google Material Symbols (fonts.google.com/icons), Rounded. The font is subset in
 * nuxt.config.ts: a new icon name must be added to that `icon_names` list too.
 */
withDefaults(defineProps<{ name: string; size?: number; fill?: boolean; weight?: number }>(), {
  size: 18,
  fill: false,
  weight: 500,
});
</script>

<template>
  <span
    class="m-icon"
    aria-hidden="true"
    :style="{ fontSize: `${size}px`, fontVariationSettings: `'FILL' ${fill ? 1 : 0}, 'wght' ${weight}, 'opsz' ${size <= 20 ? 20 : 24}` }"
  >{{ name }}</span>
</template>

<style scoped>
.m-icon {
  font-family: 'Material Symbols Rounded';
  font-weight: normal;
  font-style: normal;
  line-height: 1;
  letter-spacing: normal;
  text-transform: none;
  display: inline-block;
  white-space: nowrap;
  direction: ltr;
  -webkit-font-smoothing: antialiased;
  user-select: none;
  flex-shrink: 0;
  width: 1em;
  overflow: hidden;
}
</style>
