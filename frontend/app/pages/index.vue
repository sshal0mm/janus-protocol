<script setup lang="ts">
// The home page is Predictions: "/" forwards to /predictions (Perps lives at /perps).
definePageMeta({ middleware: () => navigateTo('/predictions', { replace: true }) });
</script>

<template>
  <div />
</template>
