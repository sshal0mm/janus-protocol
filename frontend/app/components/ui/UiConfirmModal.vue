<script setup lang="ts">
import { AlertTriangle } from 'lucide-vue-next';
import UiModal from './UiModal.vue';

withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    description: string;
    confirmLabel?: string;
    danger?: boolean;
    busy?: boolean;
  }>(),
  {
    confirmLabel: 'Confirm',
    danger: false,
    busy: false,
  },
);

const emit = defineEmits<{ (e: 'confirm'): void; (e: 'cancel'): void }>();
</script>

<template>
  <UiModal :open="open" :title="title" size="sm" @close="emit('cancel')">
    <template #icon>
      <AlertTriangle :size="17" :class="danger ? 'text-short' : 'text-purple'" />
    </template>
    <p class="confirm-desc text-muted">{{ description }}</p>
    <div class="confirm-actions">
      <button type="button" class="confirm-btn" :disabled="busy" @click="emit('cancel')">
        Cancel
      </button>
      <button
        type="button"
        class="confirm-btn"
        :class="danger ? 'btn-short' : 'btn-primary'"
        :disabled="busy"
        @click="emit('confirm')"
      >
        {{ busy ? 'Submitting...' : confirmLabel }}
      </button>
    </div>
  </UiModal>
</template>

<style scoped>
.confirm-desc {
  margin: 0;
  font-size: var(--jn-text-sm);
  line-height: 1.5;
}

.confirm-actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
  margin-top: 4px;
}

.confirm-btn {
  padding: 9px 14px;
}
</style>
