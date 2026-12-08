<script setup lang="ts">
import { AlertTriangle, CheckCircle2, Inbox, Loader2, RefreshCw } from 'lucide-vue-next';

withDefaults(
  defineProps<{
    kind: 'loading' | 'empty' | 'error' | 'success';
    title: string;
    description?: string;
    retryLabel?: string;
  }>(),
  { retryLabel: 'Retry' },
);

const emit = defineEmits<{ (e: 'retry'): void }>();
</script>

<template>
  <div
    class="jn-state"
    :role="kind === 'error' ? 'alert' : 'status'"
    :aria-busy="kind === 'loading' ? 'true' : undefined"
  >
    <Loader2 v-if="kind === 'loading'" :size="22" class="jn-spin text-purple" />
    <AlertTriangle v-else-if="kind === 'error'" :size="22" class="text-short" />
    <CheckCircle2 v-else-if="kind === 'success'" :size="22" class="state-ok" />
    <Inbox v-else :size="22" class="text-dim" />

    <div class="jn-state-title">{{ title }}</div>
    <p v-if="description" class="jn-state-desc text-muted">{{ description }}</p>

    <button
      v-if="kind === 'error'"
      type="button"
      class="jn-mini-btn"
      @click="emit('retry')"
    >
      <RefreshCw :size="13" />
      <span>{{ retryLabel }}</span>
    </button>
  </div>
</template>

<style scoped>
.state-ok {
  color: #22c55e;
}
.jn-state {
  padding: 28px 16px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  gap: 8px;
}

.jn-state-title {
  font-size: var(--jn-text-body);
  font-weight: 600;
  color: var(--jn-text);
}

.jn-state-desc {
  margin: 0;
  font-size: var(--jn-text-sm);
  max-width: 44ch;
}
</style>
