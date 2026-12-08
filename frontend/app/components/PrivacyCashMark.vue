<script setup lang="ts">
/** Privacy Cash's own logo (the shielded pool Janus routes deposits through). */
withDefaults(defineProps<{ size?: number; withName?: boolean }>(), { size: 16, withName: false });
</script>

<template>
  <span class="pcm">
    <img src="/wallets/privacycash.png" alt="Privacy Cash" :width="size" :height="size" />
    <span v-if="withName">Privacy Cash</span>
  </span>
</template>

<style scoped>
.pcm {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  vertical-align: middle;
}
img {
  border-radius: 50%;
  object-fit: cover;
  flex-shrink: 0;
}
</style>
