<script setup lang="ts">
import { CandlestickChart, Compass, Search } from 'lucide-vue-next';
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue';
import { useRoute } from 'vue-router';
import { useOnboarding } from '../composables/useOnboarding';
import MIcon from './ui/MIcon.vue';
import JanusWordmark from './JanusWordmark.vue';
import PredSearchPalette from './predictions/PredSearchPalette.vue';
import { useJanusApi } from '../composables/useJanusApi';
import { CATEGORY_ORDER, predSection, usePredFeed } from '../composables/usePredFeed';
import { usePredSearch } from '../composables/usePredictionMarkets';
import {
  activeSession,
  clearActiveSession,
  demoMode,
  refreshVaultBalances,
  rootPubkey,
  shortAddress,
  vaultBalances,
} from '../composables/walletState';

// The drawer (and the wallet / Shield crypto it needs) loads on first open, not with the page.
const AccountDrawer = defineAsyncComponent(() => import('./AccountDrawer.vue'));

const emit = defineEmits<{ (e: 'open-connect'): void; (e: 'open-session'): void }>();

const route = useRoute();
const api = useJanusApi();
const { show: openSearch } = usePredSearch();
const { drawerOpen } = useOnboarding();

// Reconnect the last wallet after first paint; the wallet code arrives in its own chunk.
onMounted(() => {
  // Property access (not a bare name) so Nuxt's auto-import doesn't add a static import back.
  void import('../composables/useSolanaWallet').then((m) => m.useSolanaWallet().tryAutoReconnect(clearActiveSession));
});
const drawerEver = ref(false);
watch(drawerOpen, (v) => v && (drawerEver.value = true), { immediate: true });
watch(
  activeSession,
  (s) => {
    if (s) void refreshVaultBalances(api.getWalletBalances);
  },
  { immediate: true },
);

const links = [
  { to: '/predictions', label: 'Predictions', icon: Compass, match: (p: string) => p.startsWith('/predictions') },
  { to: '/perps', label: 'Perps', icon: CandlestickChart, match: (p: string) => p.startsWith('/perps') },
];
const onPredictions = computed(() => route.path.startsWith('/predictions'));

// Second row: Trending · Live · categories (from the shared feed).
const feed = usePredFeed();
// The category row needs the feed on every predictions page, not only the home page.
let feedOn = false;
watch(
  onPredictions,
  (on) => {
    if (on && !feedOn) feed.start();
    if (!on && feedOn) feed.stop();
    feedOn = on;
  },
  { immediate: true },
);
const title = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
// World's and Jupiter's tabs, which Solana traders already know: Trending, Live, Upcoming, New.
const SECTION_TABS = [
  { key: 'trending', label: 'Trending', icon: 'local_fire_department' },
  { key: 'live', label: 'Live', icon: '' },
  { key: 'upcoming', label: 'Upcoming', icon: 'event_upcoming' },
  { key: 'new', label: 'New', icon: 'auto_awesome' },
];
function pick(section: string) {
  predSection.value = section;
  if (route.path !== '/predictions') void navigateTo('/predictions');
  else window.scrollTo({ top: 0, behavior: 'smooth' });
}

/** Deterministic avatar colours from the address, so the pill is recognisably yours. */
const avatar = computed(() => {
  const s = rootPubkey.value || '';
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `linear-gradient(135deg, hsl(${h % 360} 70% 60%), hsl(${(h >> 8) % 360} 70% 45%))`;
});
</script>

<template>
  <header class="top-nav">
    <div class="nav-row container">
      <NuxtLink to="/predictions" class="brand" aria-label="Janus home">
        <JanusWordmark :height="30" />
      </NuxtLink>
      <nav class="nav-links" aria-label="Primary">
        <NuxtLink v-for="l in links" :key="l.to" :to="l.to" class="nav-link" :class="{ active: l.match(route.path) }">
          {{ l.label }}
        </NuxtLink>
      </nav>

      <button type="button" class="nav-search" aria-label="Search Markets" @click="openSearch()">
        <Search :size="16" />
        <span class="nav-search-text">Search Markets</span>
        <kbd>/</kbd>
      </button>

      <div class="nav-right">
        <template v-if="!rootPubkey">
          <!-- One way in: a wallet or Google/email both land in the same place, so one button. -->
          <button type="button" class="btn-primary pill" @click="emit('open-connect')">Start Trading</button>
        </template>
        <template v-else>
          <NuxtLink
            v-if="demoMode"
            to="/proof"
            class="demo-pill"
            title="Judge Demo Mode ($0 · Simulated). Click to inspect 16 live mainnet proofs."
          >
            DEMO · $0
          </NuxtLink>
          <button
            type="button"
            class="cash"
            :class="{ locked: !activeSession }"
            :title="activeSession ? 'Your private USDC balance in your Shield' : 'Shield locked. Click to unlock with your PIN.'"
            @click="drawerOpen = true"
          >
            <MIcon :name="activeSession ? 'shield_lock' : 'lock'" :size="18" fill class="cash-icon" />
            <span class="cash-text">
              <span class="cash-label">Shield</span>
              <!-- Locked: the red padlock says it all; unlocked: the balance. -->
              <template v-if="activeSession">
                <span class="cash-dot">·</span>
                <strong class="mono">{{ vaultBalances ? `$${vaultBalances.usdc.toFixed(2)}` : '…' }}</strong>
              </template>
            </span>
          </button>
          <button type="button" class="account-pill" aria-label="Open account" @click="drawerOpen = true">
            <span class="avatar" :style="{ background: avatar }" />
            <span class="mono">{{ shortAddress(rootPubkey, 4) }}</span>
          </button>
        </template>
      </div>
    </div>

    <div v-if="onPredictions" class="sub-row container">
      <nav class="cats" aria-label="Prediction sections">
        <button
          v-for="t in SECTION_TABS"
          :key="t.key"
          type="button"
          :class="{ active: predSection === t.key, live: t.key === 'live' }"
          @click="pick(t.key)"
        >
          <i v-if="t.key === 'live'" class="pulse" />
          <MIcon v-else :name="t.icon" :size="18" :fill="predSection === t.key" />
          {{ t.label }}<span v-if="t.key === 'live' && feed.liveCount.value" class="count">{{ feed.liveCount.value }}</span>
        </button>
        <span class="sep" aria-hidden="true" />
        <button v-for="c in CATEGORY_ORDER" :key="c" type="button" :class="{ active: predSection === c }" @click="pick(c)">
          {{ title(c) }}
        </button>
      </nav>
    </div>
    <PredSearchPalette />
  </header>

  <!-- Phones: product switcher as a bottom tab bar (outside the header: its backdrop-filter
       would otherwise become the containing block for position: fixed). -->
  <nav class="mobile-tabbar" aria-label="Primary">
    <NuxtLink v-for="l in links" :key="l.to" :to="l.to" class="tab-item" :class="{ active: l.match(route.path) }">
      <component :is="l.icon" :size="19" />
      <span>{{ l.label }}</span>
    </NuxtLink>
  </nav>

  <AccountDrawer v-if="drawerEver" :open="drawerOpen" @close="drawerOpen = false" @open-session="emit('open-session')" />
</template>

<style scoped>
.top-nav {
  position: sticky;
  top: 0;
  z-index: 40;
  background: rgb(0 0 0 / 0.72);
  backdrop-filter: blur(14px);
  -webkit-backdrop-filter: blur(14px);
}
/* Same centered column as every page; the divider stays inside it. */
.container {
  max-width: var(--jn-page-max);
  margin: 0 auto;
  padding: 0 var(--jn-page-pad);
}
.nav-row {
  height: 64px;
  display: flex;
  align-items: center;
  gap: 28px;
}
.brand {
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}
.nav-links {
  display: flex;
  gap: 22px;
}
.nav-link {
  font-size: 15px;
  font-weight: 600;
  color: var(--jn-text-muted);
  text-decoration: none;
  transition: color 120ms ease;
}
.nav-link:hover,
.nav-link.active {
  color: var(--jn-text);
}
.nav-search {
  flex: 1;
  max-width: 440px;
  height: 40px;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 14px;
  border: 0;
  border-radius: 12px;
  background: rgb(255 255 255 / 0.05);
  color: var(--jn-text-subtle);
  cursor: text;
  transition: background-color 120ms ease;
}
.nav-search:hover {
  background: rgb(139 92 246 / 0.09);
}
.nav-search-text {
  flex: 1;
  text-align: left;
  font-size: 14px;
}
.nav-search kbd {
  font-family: var(--jn-font-mono);
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 6px;
  background: rgb(255 255 255 / 0.06);
}
.nav-right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 10px;
}
.ghost-btn {
  height: 38px;
  padding: 0 14px;
  border: 0;
  background: none;
  color: var(--jn-text);
  font-weight: 600;
  font-size: 14px;
  cursor: pointer;
  border-radius: 12px;
}
.ghost-btn:hover {
  background: rgb(255 255 255 / 0.05);
}
.pill {
  height: 38px;
  padding: 0 18px;
  border-radius: 12px;
  font-weight: 600;
}
.cash {
  height: 38px;
  display: flex;
  align-items: center;
  gap: 8px;
  background: rgb(255 255 255 / 0.04);
  border: 0;
  border-radius: 12px;
  color: var(--jn-text);
  cursor: pointer;
  padding: 0 12px 0 10px;
  line-height: 1.15;
  transition: background-color 120ms ease;
}
.cash:hover {
  background: rgb(139 92 246 / 0.14);
}
.cash-icon {
  color: #a78bfa;
}
.cash.locked .cash-icon {
  color: #ef4444;
}
.cash-text {
  display: flex;
  align-items: baseline;
  gap: 5px;
}
.cash-dot {
  color: var(--jn-text-subtle);
}
.cash.locked strong {
  color: var(--jn-text-muted);
}
.cash-label {
  font-size: 14px;
  font-weight: 600;
  color: var(--jn-text-muted);
}
.cash strong {
  font-size: 14px;
  color: #4ade80;
}
.account-pill {
  height: 38px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px 0 5px;
  border: 0;
  border-radius: 999px;
  background: rgb(139 92 246 / 0.12);
  color: var(--jn-text);
  font-size: 13px;
  cursor: pointer;
  transition: background-color 120ms ease;
}
.account-pill:hover {
  background: rgb(139 92 246 / 0.2);
}
.demo-pill {
  height: 30px;
  display: inline-flex;
  align-items: center;
  padding: 0 10px;
  border-radius: 999px;
  background: rgb(251 191 36 / 0.14);
  border: 1px solid rgb(251 191 36 / 0.38);
  color: #fde68a;
  font-size: 11.5px;
  font-weight: 700;
  letter-spacing: 0.03em;
  text-decoration: none;
  white-space: nowrap;
}
.demo-pill:hover {
  background: rgb(251 191 36 / 0.24);
}
.avatar {
  width: 28px;
  height: 28px;
  border-radius: 50%;
}
.sub-row {
  position: relative;
}
.sub-row::after {
  content: '';
  position: absolute;
  left: var(--jn-page-pad);
  right: var(--jn-page-pad);
  bottom: 0;
  height: 1px;
  background: rgb(255 255 255 / 0.06);
}
.cats {
  display: flex;
  align-items: center;
  /* Spread the tabs across the full column, like World's row. */
  justify-content: space-between;
  gap: 18px;
  height: 48px;
  overflow-x: auto;
  scrollbar-width: none;
}
.cats::-webkit-scrollbar {
  display: none;
}
.cats button {
  position: relative;
  height: 100%;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0;
  border: 0;
  background: none;
  color: var(--jn-text-muted);
  font-size: 15px;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
}
.cats button:hover {
  color: var(--jn-text);
}
.cats button.active {
  color: var(--jn-text);
  font-weight: 700;
}
.cats button.active::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 2px;
  border-radius: 2px;
  background: #a78bfa;
  z-index: 1;
}
.cats .live .pulse {
  position: relative;
  width: 8px;
  height: 8px;
  margin: 0 3px;
  border-radius: 50%;
  background: #22c55e;
}
.cats .live .pulse::after {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: 50%;
  background: #22c55e;
  animation: live-ping 1.6s ease-out infinite;
}
@keyframes live-ping {
  0% {
    transform: scale(1);
    opacity: 0.7;
  }
  100% {
    transform: scale(2.6);
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .cats .live .pulse::after {
    animation: none;
  }
}
.cats .m-icon {
  color: var(--jn-text-subtle);
}
.cats button.active .m-icon {
  color: #a78bfa;
}
.cats .count {
  font-size: 11px;
  color: var(--jn-text-subtle);
  font-variant-numeric: tabular-nums;
}
.cats .sep {
  width: 1px;
  height: 14px;
  background: rgb(255 255 255 / 0.12);
  flex-shrink: 0;
}
.mobile-tabbar {
  display: none;
}
@media (max-width: 900px) {
  .nav-links {
    display: none;
  }
  .nav-row {
    gap: 14px;
  }
}
@media (max-width: 720px) {
  .nav-row {
    height: 56px;
  }
  .nav-search {
    max-width: none;
  }
  .nav-search-text,
  .nav-search kbd,
  .cash,
  .ghost-btn {
    display: none;
  }
  .account-pill .mono {
    display: none;
  }
  .account-pill {
    padding: 0 5px;
  }
  .mobile-tabbar {
    display: flex;
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 45;
    height: 60px;
    padding-bottom: env(safe-area-inset-bottom);
    background: rgb(0 0 0 / 0.9);
    backdrop-filter: blur(14px);
    -webkit-backdrop-filter: blur(14px);
  }
  .tab-item {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    font-size: 11px;
    color: var(--jn-text-subtle);
    text-decoration: none;
  }
  .tab-item.active {
    color: #c4b5fd;
  }
}
</style>
