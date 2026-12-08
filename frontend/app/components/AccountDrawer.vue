<script setup lang="ts">
/**
 * Account drawer (slides in from the right). Everything about "me" in one place: the
 * connected wallet, the Shield (unlock with just a PIN), cash, open positions, orders in
 * flight, and a link to the full portfolio.
 */
import { ArrowUpRight, Check, Copy, LogOut, X } from 'lucide-vue-next';
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { useOnboarding } from '../composables/useOnboarding';
import MIcon from './ui/MIcon.vue';
import TokenIcon from './TokenIcon.vue';
import VenueLogo from './predictions/VenueLogo.vue';
import PhoenixLogo from './perps/PhoenixLogo.vue';
import { perpPath } from '../composables/usePhoenixPerps';
import { useJanusApi } from '../composables/useJanusApi';
import { log } from '../composables/useLog';
import { eventPath } from '../composables/useNavIntent';
import { usePendingOrders } from '../composables/usePredictionMarkets';
import { formatMicroUsd, useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';
import { useJudgeDemo } from '../composables/useJudgeDemo';
import OutcomeName from './predictions/OutcomeName.vue';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void; (e: 'open-session'): void }>();
const { focusPinTick, welcomeOpen, feesModalOpen, sessionModalTab, hasShield, markShield } = useOnboarding();

const api = useJanusApi();
const { activeSession, vaultBalances, refreshVaultBalances, deriveAndActivate, clearActiveSession, shortAddress } = useSessionKey();
const { demoMode, demoPhxPositions, demoPhxCrossUsd, demoPredPositions, exitJudgeDemo } = useJudgeDemo();
const { rootPubkey, connectedLabel, signMessage, disconnect } = useSolanaWallet();
const { pending } = usePendingOrders();
const pinEl = ref<HTMLInputElement | null>(null);
// Opened from the Welcome modal (or any "unlock" path): put the cursor in the PIN field.
watch(
  () => [props.open, focusPinTick.value] as const,
  ([open]) => {
    // After the slide-in and after any closing modal has handed focus back.
    if (open && !activeSession.value) void nextTick(() => setTimeout(() => pinEl.value?.focus(), 260));
  },
  // The drawer is loaded lazily and often mounts already open.
  { immediate: true },
);

const pin = ref('');
const pin2 = ref('');
const usePinLock = ref(false);
const shieldMarked = ref(false);
/** First Shield for this wallet on this device: choose and confirm a PIN instead of entering one. */
const isNew = computed(() => !!rootPubkey.value && !shieldMarked.value && !hasShield(rootPubkey.value));
const unlocking = ref(false);
const unlockErr = ref<string | null>(null);
const copied = ref(false);
const positions = ref<any[]>([]);
const phoenixCollateralUsd = ref(0);
const posLoading = ref(false);

async function unlock() {
  if (unlocking.value) return;
  unlockErr.value = null;
  if (usePinLock.value) {
    if (pin.value.trim().length < 6) {
      unlockErr.value = isNew.value ? 'Choose a PIN of at least 6 characters.' : 'Your PIN is at least 6 characters.';
      return;
    }
    if (isNew.value && pin.value !== pin2.value) {
      unlockErr.value = "The two PINs don't match.";
      return;
    }
  }
  unlocking.value = true;
  try {
    await api.screenWallet(rootPubkey.value!);
    // One wallet approval opens your private trading wallet on this device.
    await deriveAndActivate({
      signMessage,
      ...(usePinLock.value ? { sessionPin: pin.value } : {}),
      sessionIndex: 0,
    });
    markShield(rootPubkey.value!);
    shieldMarked.value = true;
    pin.value = '';
    pin2.value = '';
    await refreshVaultBalances(api.getWalletBalances);
  } catch (err) {
    log.warn('unlock', err);
    unlockErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    unlocking.value = false;
  }
}

async function loadPositions() {
  if (!activeSession.value) {
    positions.value = [];
    phoenixCollateralUsd.value = 0;
    return;
  }
  if (demoMode.value) {
    phoenixCollateralUsd.value =
      demoPhxCrossUsd.value +
      demoPhxPositions.value.reduce((a, p) => a + Number(p.margin_usd || 0), 0);
    const phxMapped = demoPhxPositions.value.map((p) => ({
      ...p,
      valueUsd: Math.round((Number(p.margin_usd || 0) + Number(p.unrealized_pnl_usd || 0)) * 1_000_000),
    }));
    positions.value = [...phxMapped, ...demoPredPositions.value];
    posLoading.value = false;
    return;
  }
  posLoading.value = true;
  const owner = activeSession.value.pubkey;
  const [predLists, phx] = await Promise.all([
    Promise.all(
      ['world'].map((v) =>
        api.getPredictionPositions(owner, v).then(
          (r: any) => (Array.isArray(r?.data) ? r.data : r?.positions || []).map((p: any) => ({ ...p, venue: p.venue || v })),
          (e: unknown) => (log.warn('drawer-positions', e, { venue: v }), []),
        ),
      ),
    ),
    api.getPhoenixTrader(owner).catch((e: unknown) => (log.warn('drawer-phoenix', e), null)),
  ]);
  phoenixCollateralUsd.value = Number(phx?.total_collateral_usd || 0);
  const phxPositions = (phx?.positions || []).map((p) => ({
    ...p,
    valueUsd: Math.round((Number(p.collateral_usd || 0) + Number(p.unrealized_pnl_usd || 0)) * 1_000_000),
  }));
  positions.value = [...phxPositions, ...predLists.flat()];
  posLoading.value = false;
}

watch(
  () => [props.open, activeSession.value?.pubkey, demoPhxPositions.value, demoPhxCrossUsd.value, demoPredPositions.value],
  ([open]) => {
    if (open && activeSession.value) {
      void refreshVaultBalances(api.getWalletBalances);
      void loadPositions();
    }
  },
);

const positionsValue = computed(() =>
  positions.value.reduce((a, p) => a + Number(p.valueUsd || p.payoutUsd || 0), 0),
);
const total = computed(() => (vaultBalances.value?.usdc ?? 0) + phoenixCollateralUsd.value + positionsValue.value / 1_000_000);
const showPin = ref(false);
/** Same deterministic avatar as the header pill, so it's recognisably the same account. */
const avatar = computed(() => {
  const s = rootPubkey.value || '';
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return `linear-gradient(135deg, hsl(${h % 360} 70% 60%), hsl(${(h >> 8) % 360} 70% 45%))`;
});
const inFlight = computed(() => pending.filter((p) => p.status === 'confirming'));

async function copy() {
  if (!rootPubkey.value) return;
  try {
    await navigator.clipboard.writeText(rootPubkey.value);
    copied.value = true;
    setTimeout(() => (copied.value = false), 1400);
  } catch {
    /* clipboard blocked */
  }
}
async function signOut() {
  if (demoMode.value) {
    exitJudgeDemo();
  } else {
    clearActiveSession();
    await disconnect();
  }
  emit('close');
}
function go(path: string) {
  emit('close');
  void navigateTo(path);
}
function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape' && props.open) emit('close');
}
if (typeof window !== 'undefined') window.addEventListener('keydown', onKey);
onBeforeUnmount(() => window.removeEventListener('keydown', onKey));
</script>

<template>
  <Teleport to="body">
    <Transition name="scrim">
      <div v-if="open" class="scrim" @click="emit('close')" />
    </Transition>
    <Transition name="drawer">
      <aside v-if="open" class="drawer" role="dialog" aria-modal="true" aria-label="Account">
        <header class="d-head">
          <span class="avatar" :style="{ background: avatar }" />
          <div class="who">
            <button type="button" class="addr mono" :title="copied ? 'Copied' : 'Copy address'" @click="copy">
              {{ shortAddress(rootPubkey || '', 5) }}
              <Check v-if="copied" :size="13" class="ok" /><Copy v-else :size="13" />
            </button>
            <span>{{ connectedLabel || 'Solana Wallet' }}</span>
          </div>
          <button type="button" class="ic" aria-label="Close" @click="emit('close')"><X :size="18" /></button>
        </header>

        <!-- Unlocked: what you have, then what you can do -->
        <section v-if="activeSession" class="hero">
          <div class="hero-top">
            <span class="hero-label"><MIcon name="shield_lock" :size="15" fill /> Private Wallet Ready</span>
            <button type="button" class="lock-btn" title="Lock your private wallet on this device" @click="clearActiveSession">
              <MIcon name="lock" :size="14" /> Lock
            </button>
          </div>
          <strong class="total mono">${{ total.toFixed(2) }}</strong>
          <span class="total-sub">Total Private Balance</span>
          <div class="chips">
            <span class="chip"><TokenIcon symbol="USDC" :size="15" /><b class="mono">${{ (vaultBalances?.usdc ?? 0).toFixed(2) }}</b> Available</span>
            <span class="chip"><MIcon name="query_stats" :size="15" /><b class="mono">{{ formatMicroUsd(positionsValue) }}</b> Positions</span>
            <span class="chip"><TokenIcon symbol="SOL" :size="15" /><b class="mono">{{ (vaultBalances?.sol ?? 0).toFixed(3) }}</b> SOL Gas</span>
          </div>
          <div class="acts">
            <button type="button" class="btn-primary act" @click="sessionModalTab = 'fund'; emit('close'); emit('open-session')"><MIcon name="add" :size="17" /> Add Funds</button>
            <button type="button" class="act soft" @click="sessionModalTab = 'withdraw'; emit('close'); emit('open-session')"><MIcon name="arrow_outward" :size="17" /> Cash Out</button>
          </div>
        </section>

        <!-- Locked: 1-click unlock (optional PIN) -->
        <section v-else class="hero locked">
          <span class="lock-orb"><MIcon name="lock" :size="22" fill /></span>
          <strong class="lk-title">{{ isNew ? 'Create Private Wallet' : 'Unlock Private Wallet' }}</strong>
          <span class="lk-sub">One approval opens your private trading wallet on this device. Zero pop-ups per trade.</span>
          <form class="unlock" @submit.prevent="unlock">
            <template v-if="usePinLock">
              <div class="pin-wrap">
                <input
                  id="pin"
                  ref="pinEl"
                  v-model="pin"
                  :type="showPin ? 'text' : 'password'"
                  :autocomplete="isNew ? 'new-password' : 'current-password'"
                  :placeholder="isNew ? 'Choose a PIN (6+ characters)' : 'PIN (6+ characters)'"
                  aria-label="PIN"
                  :disabled="unlocking"
                />
                <button type="button" class="eye" tabindex="-1" :aria-label="showPin ? 'Hide PIN' : 'Show PIN'" @click="showPin = !showPin">
                  <MIcon :name="showPin ? 'visibility_off' : 'key'" :size="17" />
                </button>
              </div>
              <div v-if="isNew" class="pin-wrap">
                <input
                  v-model="pin2"
                  :type="showPin ? 'text' : 'password'"
                  autocomplete="new-password"
                  placeholder="Confirm PIN"
                  aria-label="Confirm PIN"
                  :disabled="unlocking"
                />
              </div>
            </template>
            <button type="submit" class="btn-primary act" :disabled="unlocking">
              {{ unlocking ? 'Approve in Your Wallet…' : isNew ? 'Create Private Wallet' : 'Unlock Private Wallet' }}
            </button>
            <button type="button" class="pin-opt-btn" @click="usePinLock = !usePinLock">
              {{ usePinLock ? 'Use 1-click unlock (no PIN)' : 'Use optional PIN lock (extra 2FA)' }}
            </button>
            <p v-if="unlockErr" class="err">{{ unlockErr }}</p>
            <p class="hint">Same wallet always recovers the exact same private wallet.</p>
          </form>
        </section>

        <!-- Orders in flight -->
        <section v-if="inFlight.length" class="blk">
          <h3>Confirming</h3>
          <a
            v-for="o in inFlight"
            :key="o.id"
            class="row"
            :href="`https://solscan.io/tx/${o.signature}`"
            target="_blank"
            rel="noopener noreferrer"
          >
            <i class="pend" />
            <span class="row-t">{{ o.action === 'buy' ? 'Buy' : 'Sell' }} {{ o.side.toUpperCase() }} · <OutcomeName :text="o.title" /></span>
            <ArrowUpRight :size="13" />
          </a>
        </section>

        <!-- Positions -->
        <section v-if="activeSession" class="blk">
          <div class="blk-head">
            <h3>Positions</h3>
            <button v-if="positions.length" type="button" class="see" @click="go('/portfolio')">See All</button>
          </div>
          <p v-if="posLoading && !positions.length" class="muted">Loading…</p>
          <div v-else-if="!positions.length" class="empty">
            <MIcon name="toll" :size="20" />
            <span>No positions yet. Go long or short on a perp, or buy Yes or No on a prediction.</span>
            <button type="button" class="see" @click="go('/predictions')">Browse Markets</button>
          </div>
          <button
            v-for="(p, i) in positions.slice(0, 6)"
            :key="p.pubkey || `${p.venue}-${p.symbol}` || i"
            type="button"
            class="row"
            @click="p.venue === 'phoenix' ? go(perpPath(p.symbol)) : (p.eventId ? go(eventPath({ venue: p.venue, event_id: p.eventId })) : undefined)"
          >
            <PhoenixLogo v-if="p.venue === 'phoenix'" :height="13" />
            <VenueLogo v-else :venue="p.venue" :size="16" />
            <span class="row-t">
              <template v-if="p.venue === 'phoenix'">{{ p.symbol }}-PERP</template>
              <OutcomeName v-else :text="p.marketMetadata?.title || 'Position'" />
            </span>
            <span v-if="p.venue === 'phoenix'" class="mono side" :class="p.side === 'long' ? 'y' : 'n'">{{ p.side.toUpperCase() }}</span>
            <span v-else class="mono side" :class="p.isYes ? 'y' : 'n'">{{ p.isYes ? 'YES' : 'NO' }}</span>
            <span class="mono">{{ formatMicroUsd(p.valueUsd || p.payoutUsd || 0) }}</span>
          </button>
        </section>

        <nav class="links" aria-label="Account">
          <button type="button" class="lnk" @click="go('/portfolio')"><MIcon name="account_balance_wallet" :size="18" /> Portfolio</button>
          <button type="button" class="lnk" @click="go('/proof')"><MIcon name="verified_user" :size="18" /> Privacy Proof</button>
          <button type="button" class="lnk" @click="emit('close'); feesModalOpen = true"><MIcon name="receipt_long" :size="18" /> Fees &amp; Steps</button>
          <button type="button" class="lnk" @click="emit('close'); welcomeOpen = true"><MIcon name="help" :size="18" /> How Janus Works</button>
        </nav>

        <footer class="d-foot">
          <button type="button" class="link danger" @click="signOut"><LogOut :size="15" /> Sign Out</button>
        </footer>
      </aside>
    </Transition>
  </Teleport>
</template>

<style scoped>
.scrim {
  position: fixed;
  inset: 0;
  z-index: 80;
  background: rgb(0 0 0 / 0.55);
  backdrop-filter: blur(3px);
}
.drawer {
  position: fixed;
  top: 8px;
  right: 8px;
  bottom: 8px;
  z-index: 81;
  width: min(400px, calc(100vw - 16px));
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 18px;
  overflow-y: auto;
  border-radius: 22px;
  background:
    radial-gradient(120% 40% at 100% 0%, rgb(124 58 237 / 0.22), transparent 70%),
    linear-gradient(to bottom right, rgb(255 255 255 / 0.04), transparent 50%),
    #0a0a0a;
  box-shadow: -24px 0 70px rgb(0 0 0 / 0.6);
}
.drawer-enter-active,
.drawer-leave-active {
  transition: transform 280ms cubic-bezier(0.2, 0.8, 0.2, 1), opacity 280ms ease;
}
.drawer-enter-from,
.drawer-leave-to {
  transform: translateX(calc(100% + 16px));
  opacity: 0.6;
}
.scrim-enter-active,
.scrim-leave-active {
  transition: opacity 200ms ease;
}
.scrim-enter-from,
.scrim-leave-to {
  opacity: 0;
}
.d-head {
  display: flex;
  align-items: center;
  gap: 12px;
}
.avatar {
  width: 40px;
  height: 40px;
  border-radius: 50%;
  flex-shrink: 0;
}
.who {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.addr {
  align-self: flex-start;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 0;
  background: none;
  padding: 0;
  color: var(--jn-text);
  font-size: 15px;
  font-weight: 600;
  cursor: pointer;
}
.addr:hover {
  color: #c4b5fd;
}
.who span {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.ok {
  color: #4ade80;
}
.ic {
  width: 36px;
  height: 36px;
  display: grid;
  place-items: center;
  border: 0;
  border-radius: 10px;
  background: rgb(255 255 255 / 0.05);
  color: var(--jn-text-muted);
  cursor: pointer;
}
.ic:hover {
  color: var(--jn-text);
  background: rgb(255 255 255 / 0.09);
}
.hero {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 18px;
  border-radius: 18px;
  background:
    radial-gradient(120% 120% at 100% 0%, rgb(124 58 237 / 0.3), transparent 60%),
    rgb(255 255 255 / 0.035);
}
.hero-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 6px;
}
.hero-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: #c4b5fd;
}
.lock-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 28px;
  padding: 0 10px;
  border: 0;
  border-radius: 999px;
  background: rgb(255 255 255 / 0.07);
  color: var(--jn-text-muted);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.lock-btn:hover {
  color: var(--jn-text);
}
.total {
  font-size: 34px;
  font-weight: 700;
  letter-spacing: -0.02em;
}
.total-sub {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 12px 0 14px;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 10px;
  border-radius: 999px;
  background: rgb(0 0 0 / 0.35);
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.chip b {
  color: var(--jn-text);
  font-weight: 600;
}
.acts {
  display: flex;
  gap: 8px;
}
.act {
  flex: 1;
  height: 42px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  border-radius: 12px;
  font-weight: 700;
}
.soft {
  border: 0;
  background: rgb(255 255 255 / 0.08);
  color: var(--jn-text);
  cursor: pointer;
}
.soft:hover {
  background: rgb(139 92 246 / 0.2);
}
.locked {
  align-items: center;
  text-align: center;
  gap: 6px;
}
.lock-orb {
  width: 48px;
  height: 48px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: rgb(139 92 246 / 0.2);
  color: #c4b5fd;
  margin-bottom: 4px;
}
.lk-title {
  font-size: 17px;
}
.lk-sub {
  font-size: 13px;
  color: var(--jn-text-muted);
  margin-bottom: 8px;
  line-height: 1.4;
}
.pin-opt-btn {
  border: 0;
  background: none;
  padding: 2px 4px;
  color: #c4b5fd;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  align-self: center;
}
.pin-opt-btn:hover {
  text-decoration: underline;
}
.unlock {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.pin-wrap {
  position: relative;
}
.pin-wrap input {
  width: 100%;
  height: 46px;
  padding: 0 44px 0 14px;
  border-radius: 12px;
  border: 1px solid transparent;
  background: rgb(0 0 0 / 0.4);
  color: var(--jn-text);
  font-size: 15px;
}
.pin-wrap input:focus {
  outline: none;
  border-color: rgb(139 92 246 / 0.6);
}
.eye {
  position: absolute;
  right: 6px;
  top: 6px;
  width: 34px;
  height: 34px;
  border: 0;
  border-radius: 8px;
  background: none;
  color: var(--jn-text-subtle);
  cursor: pointer;
}
.err {
  margin: 0;
  font-size: 12px;
  color: #f87171;
}
.hint {
  margin: 0;
  font-size: 12px;
  color: var(--jn-text-subtle);
  white-space: nowrap;
}
.blk {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.blk-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.blk h3 {
  margin: 0 0 4px;
  font-size: 13px;
  font-weight: 700;
  color: var(--jn-text-muted);
}
.see {
  border: 0;
  background: none;
  padding: 0;
  color: #c4b5fd;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.muted {
  margin: 0;
  font-size: 13px;
  color: var(--jn-text-subtle);
}
.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 16px;
  border-radius: 14px;
  background: rgb(255 255 255 / 0.03);
  font-size: 13px;
  color: var(--jn-text-subtle);
  text-align: center;
}
.row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 44px;
  padding: 0 10px;
  border: 0;
  border-radius: 12px;
  background: none;
  color: var(--jn-text);
  font-size: 13px;
  text-align: left;
  text-decoration: none;
  cursor: pointer;
}
.row:hover {
  background: rgb(255 255 255 / 0.05);
}
.row-t {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.side {
  font-size: 11px;
  font-weight: 700;
}
.side.y {
  color: #4ade80;
}
.side.n {
  color: #f87171;
}
.pend {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #fbbf24;
  animation: pend 1.2s ease-in-out infinite;
}
@keyframes pend {
  50% {
    opacity: 0.3;
  }
}
.links {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.lnk {
  height: 46px;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 0 14px;
  border: 0;
  border-radius: 12px;
  background: rgb(255 255 255 / 0.04);
  color: var(--jn-text);
  font-weight: 600;
  font-size: 13px;
  cursor: pointer;
}
.lnk.wide {
  grid-column: 1 / -1;
}
.lnk:hover {
  background: rgb(139 92 246 / 0.16);
}
.lnk .m-icon {
  color: #a78bfa;
}
.d-foot {
  margin-top: auto;
  display: flex;
  justify-content: center;
}
.link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 0;
  background: none;
  color: var(--jn-text-muted);
  font-weight: 600;
  font-size: 13px;
  cursor: pointer;
}
.danger:hover {
  color: #f87171;
}
</style>
