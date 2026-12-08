<script setup lang="ts">
import { computed, defineAsyncComponent, ref, watch } from 'vue';
import { useRoute } from 'vue-router';
import AppSplash from './components/AppSplash.vue';
import TopNav from './components/TopNav.vue';
import PerpTicker from './components/perps/PerpTicker.vue';
import AppFooter from './components/AppFooter.vue';
import ToastHost from './components/ui/ToastHost.vue';
import { activeSession, rootPubkey } from './composables/walletState';
import { useOnboarding } from './composables/useOnboarding';

const connectModalOpen = ref(false);
const sessionModalOpen = ref(false);
// Both modals are split out of the entry bundle and only fetched when first opened.
const ConnectWalletModal = defineAsyncComponent(() => import('./components/ConnectWalletModal.vue'));
const SessionModal = defineAsyncComponent(() => import('./components/SessionModal.vue'));
const WelcomeModal = defineAsyncComponent(() => import('./components/WelcomeModal.vue'));
const FeesGuideModal = defineAsyncComponent(() => import('./components/FeesGuideModal.vue'));
const connectEverOpen = ref(false);
const sessionEverOpen = ref(false);
watch(connectModalOpen, (v) => v && (connectEverOpen.value = true));
watch(sessionModalOpen, (v) => v && (sessionEverOpen.value = true));
// Perps uses a wider page than Predictions, like Polymarket's perps: Discover is wide, a market
// page runs nearly edge to edge so the chart and ticket get the room.
const route = useRoute();
const widthClass = computed(() => {
  // Like Polymarket: market pages run edge to edge (24px gutters), Discover is 1304px.
  if (route.path.startsWith('/perps/') && route.path !== '/perps/') return 'w-full';
  if (route.path === '/perps' || route.path === '/perps/') return 'w-wide';
  return '';
});

const { welcomeOpen, feesModalOpen, hasSeenWelcome, markWelcomeSeen, openDrawer } = useOnboarding();
const welcomeEverOpen = ref(false);
const feesEverOpen = ref(false);
watch(welcomeOpen, (v) => v && (welcomeEverOpen.value = true));
watch(feesModalOpen, (v) => v && (feesEverOpen.value = true));

/**
 * After connecting: a wallet's first visit gets the Welcome modal; everyone else goes straight
 * to the account drawer with the PIN field focused. One surface at a time, no modal hopping.
 */
function onWalletConnected() {
  connectModalOpen.value = false;
  if (activeSession.value) return;
  const w = rootPubkey.value;
  if (w && !hasSeenWelcome(w)) welcomeOpen.value = true;
  else openDrawer({ focusPin: true });
}
/** Locked: unlock in the drawer (PIN focused). Unlocked: the Shield modal (add funds, withdraw). */
function onOpenSession() {
  if (activeSession.value) sessionModalOpen.value = true;
  else if (rootPubkey.value) openDrawer({ focusPin: true });
  else connectModalOpen.value = true;
}
function onWelcomeContinue() {
  if (rootPubkey.value) markWelcomeSeen(rootPubkey.value);
  welcomeOpen.value = false;
  if (!activeSession.value && rootPubkey.value) openDrawer({ focusPin: true });
}
</script>

<template>
  <div class="app-shell" :class="widthClass">
    <NuxtLoadingIndicator color="linear-gradient(90deg, #7c3aed, #a78bfa)" :height="2" />
    <AppSplash />
    <TopNav
      @open-connect="connectModalOpen = true"
      @open-session="onOpenSession"
    />
    <!-- Perps market pages: top gainers strip, flush under the nav. -->
    <PerpTicker v-if="route.path.startsWith('/perps/') && route.path !== '/perps/'" />
    <main class="main-container">
      <NuxtPage
        @open-connect="connectModalOpen = true"
        @open-session="onOpenSession"
      />
    </main>
    <AppFooter />
    <!-- Loaded the first time each is opened, then kept mounted so the close animation plays. -->
    <ConnectWalletModal
      v-if="connectEverOpen"
      :open="connectModalOpen"
      @close="connectModalOpen = false"
      @connected="onWalletConnected"
    />
    <SessionModal
      v-if="sessionEverOpen"
      :open="sessionModalOpen"
      @close="sessionModalOpen = false"
      @open-connect="connectModalOpen = true"
    />
    <WelcomeModal v-if="welcomeEverOpen" :open="welcomeOpen" @continue="onWelcomeContinue" />
    <FeesGuideModal v-if="feesEverOpen" :open="feesModalOpen" @close="feesModalOpen = false" />
    <ToastHost />
  </div>
</template>

<style>
.app-shell.w-wide {
  --jn-page-max: 1352px; /* 1304px of content, Polymarket Discover */
}
.app-shell.w-full {
  --jn-page-max: 1678px; /* Polymarket market page: max-w 1678px, 24px gutters */
}
</style>
