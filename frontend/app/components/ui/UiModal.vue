<script setup lang="ts">
import { X } from 'lucide-vue-next';
import { onBeforeUnmount, watch } from 'vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    size?: 'sm' | 'md' | 'lg';
  }>(),
  { size: 'md' },
);

const emit = defineEmits<{ (e: 'close'): void }>();

function onKeydown(ev: KeyboardEvent) {
  if (ev.key === 'Escape' && props.open) {
    emit('close');
  }
}

watch(
  () => props.open,
  (isOpen) => {
    if (typeof document === 'undefined') return;
    document.body.style.overflow = isOpen ? 'hidden' : '';
    if (isOpen) {
      window.addEventListener('keydown', onKeydown);
    } else {
      window.removeEventListener('keydown', onKeydown);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  if (typeof document !== 'undefined') {
    document.body.style.overflow = '';
    window.removeEventListener('keydown', onKeydown);
  }
});
</script>

<template>
  <Teleport to="body">
    <Transition name="jn-modal-fade">
      <div v-if="open" class="jn-modal-scrim" @click.self="emit('close')">
        <section
          class="jn-modal-panel jn-card"
          :class="`is-${size}`"
          role="dialog"
          aria-modal="true"
          :aria-label="title"
        >
          <header class="jn-modal-head">
            <div class="jn-row-inline">
              <slot name="icon" />
              <h2 class="jn-modal-title">{{ title }}</h2>
            </div>
            <button
              type="button"
              class="jn-modal-close"
              aria-label="Close modal"
              @click="emit('close')"
            >
              <X :size="16" />
            </button>
          </header>
          <div class="jn-modal-body">
            <slot />
          </div>
          <footer class="jn-modal-legal">
            <slot name="legal">
              By continuing, you agree to the Janus
              <NuxtLink to="/terms" @click="emit('close')">Terms of Use</NuxtLink>
              and
              <NuxtLink to="/privacy" @click="emit('close')">Privacy Policy</NuxtLink>.
            </slot>
          </footer>
        </section>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.jn-modal-legal {
  margin-top: 2px;
  font-size: 11.5px;
  line-height: 1.5;
  text-align: center;
  color: var(--jn-text-subtle);
}
.jn-modal-legal a {
  color: var(--jn-brand-text);
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 2px;
}
.jn-modal-legal a:hover {
  color: #c4b5fd;
}
.jn-modal-scrim {
  position: fixed;
  inset: 0;
  z-index: 80;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
  background: rgb(10 10 12 / 0.55);
  backdrop-filter: blur(12px);
}

.jn-modal-panel {
  max-height: 90vh;
  overflow-y: auto;
  padding: 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.jn-modal-panel.is-sm {
  width: min(24rem, 100%);
}
.jn-modal-panel.is-md {
  width: min(27rem, 100%);
}
.jn-modal-panel.is-lg {
  width: min(34rem, 100%);
}

.jn-modal-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.jn-modal-title {
  margin: 0;
  font-size: var(--jn-text-heading);
  font-weight: 600;
}

.jn-modal-close {
  padding: 6px;
  border-radius: var(--jn-r-tab);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.jn-modal-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.jn-modal-fade-enter-active,
.jn-modal-fade-leave-active {
  transition: opacity var(--jn-dur) var(--jn-ease);
}

.jn-modal-fade-enter-from,
.jn-modal-fade-leave-to {
  opacity: 0;
}
</style>
