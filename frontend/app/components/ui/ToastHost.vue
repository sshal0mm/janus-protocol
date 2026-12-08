<script setup lang="ts">
import { AlertCircle, ArrowUpRight, CheckCircle2, Info, X } from 'lucide-vue-next';
import { useToast } from '../../composables/useToast';

const { toasts, dismiss } = useToast();
</script>

<template>
  <Teleport to="body">
    <div v-if="toasts.length" class="toast-stack" aria-live="polite">
      <div v-for="t in toasts" :key="t.id" class="toast-card jn-card">
        <div class="toast-icon">
          <CheckCircle2 v-if="t.kind === 'success'" :size="16" class="text-long" />
          <AlertCircle v-else-if="t.kind === 'error'" :size="16" class="text-short" />
          <Info v-else :size="16" class="text-purple" />
        </div>
        <div class="toast-copy">
          <div class="toast-title">{{ t.title }}</div>
          <div v-if="t.detail" class="toast-detail text-muted">{{ t.detail }}</div>
          <a
            v-if="t.txSignature"
            :href="`https://solscan.io/tx/${t.txSignature}`"
            target="_blank"
            rel="noopener noreferrer"
            class="toast-link text-purple mono"
          >
            <span>Solscan {{ t.txSignature.slice(0, 8) }}...</span>
            <ArrowUpRight :size="12" />
          </a>
        </div>
        <button type="button" class="toast-close" aria-label="Dismiss" @click="dismiss(t.id)">
          <X :size="14" />
        </button>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.toast-stack {
  position: fixed;
  top: 72px;
  right: 16px;
  z-index: 95;
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: min(360px, calc(100vw - 32px));
  pointer-events: none;
}

.toast-card {
  padding: 12px 14px;
  display: flex;
  align-items: flex-start;
  gap: 10px;
  pointer-events: auto;
}

.toast-icon {
  margin-top: 2px;
  flex-shrink: 0;
}

.toast-copy {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.toast-title {
  font-size: var(--jn-text-sm);
  font-weight: 600;
}

.toast-detail {
  font-size: var(--jn-text-xs);
  word-break: break-word;
}

.toast-link {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: var(--jn-text-xs);
  margin-top: 2px;
}

.toast-close {
  border: 0;
  background: transparent;
  padding: 2px;
}
</style>
