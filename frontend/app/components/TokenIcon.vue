<script setup lang="ts">
import { computed } from 'vue';

const props = withDefaults(
  defineProps<{
    symbol: string;
    size?: number;
  }>(),
  { size: 18 },
);

const norm = computed(() => props.symbol.trim().toUpperCase());
</script>

<template>
  <svg
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    class="token-svg"
    :aria-label="`${norm} logo`"
  >
    <template v-if="norm === 'SOL'">
      <defs>
        <linearGradient id="solGrad" x1="3" y1="20" x2="21" y2="4" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stop-color="#A63EFF" />
          <stop offset="50%" stop-color="#6D8DFF" />
          <stop offset="100%" stop-color="#16FF93" />
        </linearGradient>
      </defs>
      <circle cx="12" cy="12" r="11" fill="#0D0D10" stroke="rgba(255,255,255,0.14)" stroke-width="1" />
      <path d="M6.8 15.2H15.5L17.2 17H8.5L6.8 15.2Z" fill="url(#solGrad)" />
      <path d="M8.5 11.1H17.2L15.5 12.9H6.8L8.5 11.1Z" fill="url(#solGrad)" />
      <path d="M6.8 7H15.5L17.2 8.8H8.5L6.8 7Z" fill="url(#solGrad)" />
    </template>

    <template v-else-if="norm === 'BTC'">
      <circle cx="12" cy="12" r="11" fill="#F7931A" />
      <path
        d="M14.7 10.6C14.9 9.1 13.8 8.3 12.2 7.8L12.7 5.8L11.5 5.5L11 7.5C10.7 7.4 10.4 7.3 10 7.2L10.5 5.2L9.3 4.9L8.8 6.9C8.5 6.8 8.2 6.8 7.9 6.7L7.9 6.7L6.3 6.3L6 7.6C6 7.6 6.9 7.8 6.9 7.8C7.4 7.9 7.5 8.2 7.5 8.5L6.5 12.5C6.4 12.7 6.3 12.9 5.9 12.8C5.9 12.8 5.1 12.6 5.1 12.6L4.5 14L6 14.4C6.3 14.5 6.6 14.5 6.8 14.6L6.3 16.7L7.5 17L8 14.9C8.3 15 8.7 15.1 9 15.2L8.5 17.2L9.7 17.5L10.2 15.5C12.3 15.9 13.9 15.7 14.5 13.9C15 12.5 14.5 11.7 13.6 11.2C14.2 11.1 14.6 10.7 14.7 10.6ZM12.8 13.4C12.5 14.6 10.5 14 9.8 13.8L10.4 11.6C11 11.8 13.2 12.1 12.8 13.4ZM13.1 10.4C12.8 11.5 11.2 11 10.6 10.8L11.1 8.8C11.7 9 13.4 9.3 13.1 10.4Z"
        fill="#FFFFFF"
      />
    </template>

    <template v-else-if="norm === 'ETH'">
      <circle cx="12" cy="12" r="11" fill="#1E2036" stroke="rgba(255,255,255,0.14)" stroke-width="1" />
      <path d="M12 4.8L16.5 12.2L12 14.8L7.5 12.2L12 4.8Z" fill="#C98BFF" />
      <path d="M12 4.8L16.5 12.2L12 14.8V4.8Z" fill="#9D6BFF" />
      <path d="M12 15.8L16.5 13.2L12 19.3L7.5 13.2L12 15.8Z" fill="#A63EFF" />
    </template>

    <template v-else>
      <circle cx="12" cy="12" r="11" fill="#2775CA" />
      <path
        d="M12 5.5C8.4 5.5 5.5 8.4 5.5 12C5.5 15.6 8.4 18.5 12 18.5C15.6 18.5 18.5 15.6 18.5 12C18.5 8.4 15.6 5.5 12 5.5ZM12.7 15.2V16.2H11.3V15.2C10.1 15 9.3 14.3 9.2 13.3H10.5C10.6 13.8 11.1 14.2 12 14.2C12.9 14.2 13.4 13.8 13.4 13.3C13.4 12.8 13 12.5 11.8 12.2C10.3 11.9 9.4 11.3 9.4 10.1C9.4 9 10.2 8.2 11.3 8V7H12.7V8C13.8 8.2 14.5 8.9 14.6 9.8H13.3C13.2 9.3 12.7 9 12 9C11.2 9 10.7 9.4 10.7 9.9C10.7 10.4 11.2 10.7 12.3 10.9C13.9 11.3 14.8 11.9 14.8 13.1C14.8 14.2 13.9 15 12.7 15.2Z"
        fill="#FFFFFF"
      />
    </template>
  </svg>
</template>

<style scoped>
.token-svg {
  display: inline-block;
  flex-shrink: 0;
}
</style>
