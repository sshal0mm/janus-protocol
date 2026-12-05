<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useRoute } from 'vue-router';
import { useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet, type WalletProviderId } from '../composables/useSolanaWallet';

const emit = defineEmits<{ (e: 'open-session'): void }>();

const route = useRoute();
const { activeSession, shortAddress } = useSessionKey();
const {
  connectedProvider,
  rootPubkey,
  detectAvailableWallets,
  connect,
  disconnect,
} = useSolanaWallet();

const showWalletPicker = ref(false);
const availableWallets = ref<{ id: WalletProviderId; label: string; installed: boolean }[]>([]);
const walletErr = ref<string | null>(null);

onMounted(() => {
  availableWallets.value = detectAvailableWallets();
});

const navLinks = [
  { to: '/', label: 'Perps' },
  { to: '/predictions', label: 'Predictions' },
  { to: '/proof', label: 'Privacy Proof' },
];

const sessionLabel = computed(() => {
  if (!activeSession.value) return 'Start Incognito Session';
  return `Session #${activeSession.value.index} · ${shortAddress(activeSession.value.pubkey, 4)}`;
});

async function handleConnect(id: WalletProviderId) {
  walletErr.value = null;
  try {
    await connect(id);
    showWalletPicker.value = false;
  } catch (err) {
    walletErr.value = err instanceof Error ? err.message : String(err);
  }
}
</script>

<template>
  <header class="top-nav">
    <div class="nav-inner">
      <div class="nav-left">
        <NuxtLink to="/" class="brand-link">
          <svg width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true">
            <rect x="2" y="2" width="20" height="20" rx="4" stroke="#E5A93C" stroke-width="1.6" />
            <path d="M12 5V19" stroke="#E5A93C" stroke-width="1.5" />
            <path d="M6.5 9C8.2 9 9.5 10.3 9.5 12C9.5 13.7 8.2 15 6.5 15" stroke="#F1F5F9" stroke-width="1.5" stroke-linecap="round" />
            <path d="M17.5 9C15.8 9 14.5 10.3 14.5 12C14.5 13.7 15.8 15 17.5 15" stroke="#E5A93C" stroke-width="1.5" stroke-linecap="round" />
          </svg>
          <span class="brand-wordmark">Janus</span>
        </NuxtLink>

        <nav class="nav-links" aria-label="Primary">
          <NuxtLink
            v-for="link in navLinks"
            :key="link.to"
            :to="link.to"
            class="nav-item"
            :class="{ active: route.path === link.to }"
          >
            {{ link.label }}
          </NuxtLink>
        </nav>
      </div>

      <div class="nav-right">
        <button
          type="button"
          class="session-btn"
          :class="activeSession ? 'session-active' : ''"
          @click="emit('open-session')"
        >
          <span class="status-dot" :class="activeSession ? 'dot-green' : 'dot-brass'" />
          <span class="mono">{{ sessionLabel }}</span>
        </button>

        <div class="wallet-wrap">
          <button
            v-if="!rootPubkey"
            type="button"
            class="btn-primary wallet-btn"
            @click="showWalletPicker = !showWalletPicker"
          >
            Connect Wallet
          </button>
          <button
            v-else
            type="button"
            class="wallet-connected mono"
            @click="disconnect"
            :title="`Connected via ${connectedProvider}; click to disconnect`"
          >
            Root: {{ shortAddress(rootPubkey, 4) }}
          </button>

          <div v-if="showWalletPicker && !rootPubkey" class="wallet-menu panel">
            <div class="menu-title">Select Solana wallet</div>
            <button
              v-for="w in availableWallets"
              :key="w.id"
              type="button"
              class="menu-item"
              @click="handleConnect(w.id)"
            >
              <span>{{ w.label }}</span>
              <span class="text-sm text-muted">{{ w.installed ? 'Detected' : 'Not detected' }}</span>
            </button>
            <p v-if="walletErr" class="text-short wallet-err">{{ walletErr }}</p>
            <p class="text-dim wallet-note">
              Software extension signing required for Privacy Cash (hardware Ledger blocks raw signMessage).
            </p>
          </div>
        </div>
      </div>
    </div>
  </header>
</template>

<style scoped>
.top-nav {
  height: 56px;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-panel);
  position: sticky;
  top: 0;
  z-index: 40;
}

.nav-inner {
  max-width: 1480px;
  height: 100%;
  margin: 0 auto;
  padding: 0 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.nav-left {
  display: flex;
  align-items: center;
  gap: 24px;
}

.brand-link {
  display: inline-flex;
  align-items: center;
  gap: 10px;
}

.brand-wordmark {
  font-size: 1.15rem;
  font-weight: 700;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}

.nav-links {
  display: flex;
  align-items: center;
  gap: 6px;
}

.nav-item {
  padding: 6px 12px;
  border-radius: var(--radius-sm);
  font-size: var(--text-body);
  font-weight: 500;
  color: var(--ink-secondary);
  transition: color 160ms ease-out, background-color 160ms ease-out;
}

.nav-item:hover {
  color: var(--ink-primary);
  background: var(--bg-input);
}

.nav-item.active {
  color: var(--accent-brass);
  background: var(--accent-brass-dim);
}

.nav-right {
  display: flex;
  align-items: center;
  gap: 10px;
}

.session-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 7px 12px;
  font-size: var(--text-sm);
}

.session-active {
  border-color: rgba(16, 185, 129, 0.4);
  background: var(--signal-long-dim);
  color: var(--signal-long);
}

.status-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
}

.dot-green { background: var(--signal-long); }
.dot-brass { background: var(--accent-brass); }

.wallet-wrap {
  position: relative;
}

.wallet-btn, .wallet-connected {
  padding: 7px 14px;
  font-size: var(--text-sm);
}

.wallet-menu {
  position: absolute;
  right: 0;
  top: calc(100% + 8px);
  width: 272px;
  padding: 12px;
  z-index: 50;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.menu-title {
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--ink-secondary);
}

.menu-item {
  width: 100%;
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 8px 10px;
}

.wallet-err {
  margin: 0;
  font-size: var(--text-sm);
}

.wallet-note {
  margin: 0;
  font-size: var(--text-sm);
  line-height: 1.35;
}

@media (max-width: 760px) {
  .top-nav {
    height: auto;
    padding: 8px 0;
  }
  .nav-inner {
    flex-wrap: wrap;
    gap: 8px;
  }
  .nav-left {
    width: 100%;
    justify-content: space-between;
    gap: 10px;
  }
  .nav-right {
    width: 100%;
    justify-content: space-between;
  }
  .nav-item {
    padding: 5px 8px;
    font-size: var(--text-sm);
  }
}
</style>
