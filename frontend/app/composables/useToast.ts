import { ref } from 'vue';

export interface ToastItem {
  id: string;
  kind: 'info' | 'success' | 'error';
  title: string;
  detail?: string;
  txSignature?: string;
}

const toasts = ref<ToastItem[]>([]);

export function useToast() {
  function dismiss(id: string) {
    toasts.value = toasts.value.filter((t) => t.id !== id);
  }

  function push(item: Omit<ToastItem, 'id'>, ttlMs = 5500) {
    const id = `toast-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`;
    const deduped = toasts.value.filter(
      (t) => !(t.kind === item.kind && t.title === item.title && (t.detail || '') === (item.detail || '')),
    );
    toasts.value = [...deduped.slice(-3), { ...item, id }];
    if (ttlMs > 0 && typeof setTimeout !== 'undefined') {
      setTimeout(() => dismiss(id), ttlMs);
    }
    return id;
  }

  return {
    toasts,
    dismiss,
    info: (title: string, detail?: string) => push({ kind: 'info', title, detail }),
    success: (title: string, detail?: string, txSignature?: string) =>
      push({ kind: 'success', title, detail, txSignature }, 7500),
    error: (title: string, detail?: string) => push({ kind: 'error', title, detail }, 7000),
  };
}
