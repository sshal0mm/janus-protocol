<script setup lang="ts">
import {
  CandlestickChart,
  Check,
  ChevronDown,
  Compass,
  Copy,
  Lock,
  LogOut,
  ShieldCheck,
  SlidersHorizontal,
  Wallet,
} from 'lucide-vue-next';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRoute } from 'vue-router';
import { useJanusApi } from '../composables/useJanusApi';
import { useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet, type WalletProviderId } from '../composables/useSolanaWallet';

const emit = defineEmits<{ (e: 'open-session'): void }>();

const route = useRoute();
const api = useJanusApi();
const { activeSession, vaultBalances, refreshVaultBalances, clearActiveSession, shortAddress } =
  useSessionKey();
const { connectedProvider, rootPubkey, detectAvailableWallets, connect, disconnect } =
  useSolanaWallet();

const showWalletPicker = ref(false);
const showAccountMenu = ref(false);
const copiedPubkey = ref<string | null>(null);
const availableWallets = ref<{ id: WalletProviderId; label: string; installed: boolean }[]>([]);
const walletErr = ref<string | null>(null);

function handleKeydown(ev: KeyboardEvent) {
  if (ev.key === 'Escape') {
    showWalletPicker.value = false;
    showAccountMenu.value = false;
  }
}

onMounted(() => {
  availableWallets.value = detectAvailableWallets();
  if (typeof window !== 'undefined') {
    window.addEventListener('keydown', handleKeydown);
  }
});

onBeforeUnmount(() => {
  if (typeof window !== 'undefined') {
    window.removeEventListener('keydown', handleKeydown);
  }
});

watch(
  activeSession,
  (sess) => {
    if (sess) {
      void refreshVaultBalances(api.getWalletBalances);
    }
  },
  { immediate: true },
);

const navLinks = [
  { to: '/', label: 'Perps', icon: CandlestickChart },
  { to: '/predictions', label: 'Predictions', icon: Compass },
  { to: '/proof', label: 'Privacy Proof', icon: ShieldCheck },
];

const vaultSummaryLabel = computed(() => {
  if (!activeSession.value) return 'Open Janus Engine';
  const b = vaultBalances.value;
  if (b) {
    return `Vault #${activeSession.value.index} · ${b.sol.toFixed(2)} SOL · $${b.usdc.toFixed(2)}`;
  }
  return `Vault #${activeSession.value.index} · ${shortAddress(activeSession.value.pubkey, 4)}`;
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

async function copyAddress(addr: string) {
  try {
    await navigator.clipboard.writeText(addr);
    copiedPubkey.value = addr;
    setTimeout(() => {
      if (copiedPubkey.value === addr) copiedPubkey.value = null;
    }, 1600);
  } catch {
    // Clipboard unavailable.
  }
}

async function handleDisconnect() {
  showAccountMenu.value = false;
  await disconnect();
}
</script>

<template>
  <header class="top-nav">
    <div class="nav-inner">
      <div class="nav-left">
        <NuxtLink to="/" class="brand-link">
          <svg width="28" height="28" viewBox="0 0 28 28" fill="none" aria-hidden="true">
            <defs>
              <linearGradient id="janusBrandGrad" x1="2" y1="2" x2="26" y2="26" gradientUnits="userSpaceOnUse">
                <stop offset="0%" stop-color="#A63EFF" />
                <stop offset="100%" stop-color="#16FF93" />
              </linearGradient>
            </defs>
            <rect
              x="1.5"
              y="1.5"
              width="25"
              height="25"
              rx="7"
              fill="#0D0D10"
              stroke="url(#janusBrandGrad)"
              stroke-width="1.6"
            />
            <path d="M14 5.5V22.5" stroke="rgba(255,255,255,0.28)" stroke-width="1.3" />
            <path
              d="M7.5 10.5C9.4 10.5 11 12.1 11 14C11 15.9 9.4 17.5 7.5 17.5"
              stroke="#A63EFF"
              stroke-width="1.9"
              stroke-linecap="round"
            />
            <path
              d="M20.5 10.5C18.6 10.5 17 12.1 17 14C17 15.9 18.6 17.5 20.5 17.5"
              stroke="#16FF93"
              stroke-width="1.9"
              stroke-linecap="round"
            />
          </svg>
          <span class="brand-wordmark">Janus</span>
          <span class="brand-badge mono">PROTOCOL</span>
        </NuxtLink>

        <nav class="nav-links" aria-label="Primary">
          <NuxtLink
            v-for="link in navLinks"
            :key="link.to"
            :to="link.to"
            class="nav-item"
            :class="{ active: route.path === link.to }"
          >
            <component :is="link.icon" :size="15" />
            <span>{{ link.label }}</span>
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
          <span class="status-dot" :class="activeSession ? 'dot-green' : 'dot-purple'" />
          <SlidersHorizontal v-if="!activeSession" :size="14" />
          <ShieldCheck v-else :size="14" />
          <span class="mono">{{ vaultSummaryLabel }}</span>
        </button>

        <div class="wallet-wrap">
          <button
            v-if="!rootPubkey"
            type="button"
            class="btn-primary wallet-btn"
            @click="showWalletPicker = !showWalletPicker"
          >
            <Wallet :size="15" />
            <span>Connect Wallet</span>
          </button>

          <button
            v-else
            type="button"
            class="wallet-connected mono"
            @click="showAccountMenu = !showAccountMenu"
          >
            <span class="status-dot dot-green" />
            <span>{{ shortAddress(rootPubkey, 4) }}</span>
            <ChevronDown :size="14" class="text-muted" />
          </button>

          <div v-if="showWalletPicker && !rootPubkey" class="wallet-menu panel">
            <div class="menu-title">Connect Solana Wallet</div>
            <button
              v-for="w in availableWallets"
              :key="w.id"
              type="button"
              class="menu-item"
              @click="handleConnect(w.id)"
            >
              <span>{{ w.label }}</span>
              <span class="text-xs" :class="w.installed ? 'text-long' : 'text-dim'">
                {{ w.installed ? 'Ready' : 'Not detected' }}
              </span>
            </button>
            <p v-if="walletErr" class="text-short wallet-err">{{ walletErr }}</p>
            <p class="text-dim wallet-note">
              Software extension signing required to authorize client-side shielded UTXO notes.
            </p>
          </div>

          <div v-if="showAccountMenu && rootPubkey" class="wallet-menu panel">
            <div class="menu-title">
              {{ connectedProvider ? connectedProvider.toUpperCase() : 'ROOT WALLET' }}
            </div>
            <button type="button" class="menu-item" @click="copyAddress(rootPubkey)">
              <span class="row-inline"><Copy :size="14" /> Copy Root Address</span>
              <Check v-if="copiedPubkey === rootPubkey" :size="14" class="text-long" />
            </button>
            <button
              type="button"
              class="menu-item"
              @click="showAccountMenu = false; emit('open-session')"
            >
              <span class="row-inline"><SlidersHorizontal :size="14" /> Open Janus Engine</span>
            </button>
            <button
              v-if="activeSession"
              type="button"
              class="menu-item"
              @click="clearActiveSession(); showAccountMenu = false"
            >
              <span class="row-inline"><Lock :size="14" /> Lock Janus Vault</span>
            </button>
            <button type="button" class="menu-item text-short" @click="handleDisconnect">
              <span class="row-inline"><LogOut :size="14" /> Disconnect Wallet</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  </header>
</template>

<style scoped>
.top-nav {
  height: 58px;
  border-bottom: 1px solid var(--border-subtle);
  background: rgba(13, 13, 16, 0.88);
  backdrop-filter: blur(12px);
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
  gap: 22px;
}

.brand-link {
  display: inline-flex;
  align-items: center;
  gap: 9px;
}

.brand-wordmark {
  font-size: 1.15rem;
  font-weight: 700;
  letter-spacing: -0.025em;
  color: var(--ink-primary);
}

.brand-badge {
  font-size: 0.65rem;
  letter-spacing: 0.08em;
  padding: 2px 7px;
  border-radius: 999px;
  background: var(--accent-purple-dim);
  color: var(--accent-purple-light);
}

.nav-links {
  display: flex;
  align-items: center;
  gap: 4px;
}

.nav-item {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 7px 12px;
  border-radius: 10px;
  font-size: var(--text-body);
  font-weight: 500;
  color: var(--ink-secondary);
  transition: color 160ms ease-out, background-color 160ms ease-out;
}

.nav-item:hover {
  color: var(--ink-primary);
  background: rgba(255, 255, 255, 0.05);
}

.nav-item.active {
  color: var(--accent-green);
  background: var(--accent-green-dim);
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
  padding: 7px 13px;
  font-size: var(--text-sm);
  border-radius: 10px;
}

.session-active {
  border-color: rgba(22, 255, 147, 0.35);
  background: var(--accent-green-dim);
  color: var(--accent-green);
}

.status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
}

.dot-green {
  background: var(--accent-green);
  box-shadow: 0 0 8px rgba(22, 255, 147, 0.6);
}
.dot-purple {
  background: var(--accent-purple-light);
}

.wallet-wrap {
  position: relative;
}

.wallet-btn,
.wallet-connected {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 7px 14px;
  font-size: var(--text-sm);
  border-radius: 10px;
}

.wallet-menu {
  position: absolute;
  right: 0;
  top: calc(100% + 8px);
  width: 280px;
  padding: 14px;
  z-index: 50;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.menu-title {
  font-size: var(--text-xs);
  font-weight: 600;
  letter-spacing: 0.06em;
  color: var(--ink-muted);
}

.menu-item {
  width: 100%;
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 8px 10px;
  font-size: var(--text-sm);
}

.row-inline {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.wallet-err {
  margin: 0;
  font-size: var(--text-sm);
}

.wallet-note {
  margin: 0;
  font-size: var(--text-xs);
  line-height: 1.4;
}

@media (max-width: 820px) {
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
    gap: 6px;
  }
  .nav-right {
    width: 100%;
    justify-content: space-between;
  }
  .brand-wordmark {
    display: none;
  }
  .brand-badge {
    display: none;
  }
  .nav-item {
    padding: 5px 8px;
    font-size: var(--text-xs);
    white-space: nowrap;
  }
}
</style>
