<script setup lang="ts">
/** Portfolio: Shield cash, open positions across Phoenix + Predictions, and recent orders. */
import { computed, onMounted, ref, watch } from 'vue';
import PhoenixLogo from '../components/perps/PhoenixLogo.vue';
import VenueLogo from '../components/predictions/VenueLogo.vue';
import UiConfirmModal from '../components/ui/UiConfirmModal.vue';
import UiSkeleton from '../components/ui/UiSkeleton.vue';
import UiStateBlock from '../components/ui/UiStateBlock.vue';
import { useJanusApi, type PhoenixPosition } from '../composables/useJanusApi';
import { log } from '../composables/useLog';
import { eventPath } from '../composables/useNavIntent';
import { perpPath, perpPrice } from '../composables/usePhoenixPerps';
import { usePhoenixTrade } from '../composables/usePhoenixTrade';
import { usePendingOrders } from '../composables/usePredictionMarkets';
import { formatMicroUsd, useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';
import { useJudgeDemo } from '../composables/useJudgeDemo';
import { useToast } from '../composables/useToast';
import OutcomeName from '../components/predictions/OutcomeName.vue';

const emit = defineEmits<{ (e: 'open-connect'): void; (e: 'open-session'): void }>();
const api = useJanusApi();
const toast = useToast();
const phoenixTrade = usePhoenixTrade();
const { demoMode, demoPhxPositions, demoPhxCrossUsd, demoPredPositions, startJudgeDemo, closeDemoPerp, moveDemoPhoenixToShield } =
  useJudgeDemo();
const { activeSession, vaultBalances, refreshVaultBalances } = useSessionKey();
const { rootPubkey } = useSolanaWallet();
const { pending } = usePendingOrders();

const positions = ref<any[]>([]);
const phxPositions = ref<PhoenixPosition[]>([]);
const phxCrossUsd = ref(0);
const phxTotalUsd = ref(0);
const loading = ref(false);
const err = ref<string | null>(null);
const closeTarget = ref<PhoenixPosition | null>(null);
const closeBusy = ref(false);
const withdrawBusy = ref(false);

async function load() {
  if (!activeSession.value) return;
  if (demoMode.value) {
    loading.value = false;
    err.value = null;
    positions.value = demoPredPositions.value;
    phxPositions.value = demoPhxPositions.value;
    phxCrossUsd.value = demoPhxCrossUsd.value;
    phxTotalUsd.value =
      demoPhxCrossUsd.value +
      demoPhxPositions.value.reduce((a, p) => a + Number(p.margin_usd || 0), 0);
    return;
  }
  loading.value = true;
  err.value = null;
  const owner = activeSession.value.pubkey;
  void refreshVaultBalances(api.getWalletBalances);
  const [predResults, phxRes] = await Promise.all([
    Promise.allSettled(
      ['jupiter_prediction', 'world'].map((v) =>
        api.getPredictionPositions(owner, v).then((r: any) =>
          (Array.isArray(r?.data) ? r.data : r?.positions || []).map((p: any) => ({ ...p, venue: p.venue || v })),
        ),
      ),
    ),
    api.getPhoenixTrader(owner).catch((e: unknown) => (log.warn('portfolio-phoenix', e), null)),
  ]);
  positions.value = predResults.flatMap((r) => (r.status === 'fulfilled' ? r.value : []));
  phxPositions.value = phxRes?.positions || [];
  phxCrossUsd.value = Number(phxRes?.cross_collateral_usd || 0);
  phxTotalUsd.value = Number(phxRes?.total_collateral_usd || 0);
  const failed = predResults.filter((r) => r.status === 'rejected');
  if (failed.length && !phxRes) {
    failed.forEach((f) => log.warn('portfolio', (f as PromiseRejectedResult).reason));
    err.value = failed.length === predResults.length ? 'Positions did not load.' : 'Some positions did not load.';
  }
  loading.value = false;
}
onMounted(load);
watch([() => activeSession.value?.pubkey, () => demoPredPositions.value, () => demoPhxPositions.value, () => demoPhxCrossUsd.value], load);

async function confirmClose() {
  if (!activeSession.value || !closeTarget.value) return;
  closeBusy.value = true;
  const pos = closeTarget.value;
  try {
    if (demoMode.value) {
      const { sig } = closeDemoPerp(pos);
      toast.success(`Simulated Close: ${pos.symbol} ${pos.side.toUpperCase()}`, 'Settled to simulated Phoenix margin.', sig);
      closeTarget.value = null;
      await load();
      return;
    }
    const sig = await phoenixTrade.closePosition(activeSession.value.keypair, pos);
    toast.success(`Closed ${pos.symbol} ${pos.side.toUpperCase()}`, 'Position settled back to Phoenix margin.', sig);
    closeTarget.value = null;
    await load();
  } catch (e) {
    toast.error('Close Failed', e instanceof Error ? e.message : String(e));
  } finally {
    closeBusy.value = false;
  }
}

async function handleWithdrawMargin() {
  if (!activeSession.value || phxCrossUsd.value < 1) return;
  withdrawBusy.value = true;
  try {
    if (demoMode.value) {
      const { sig, netUsd } = moveDemoPhoenixToShield();
      toast.success(`Simulated Move: $${netUsd.toFixed(2)} USDC to Shield`, 'Instant unwrap (~0.19% Ember fee, $0 simulated).', sig);
      await load();
      return;
    }
    const amt = Math.floor(phxCrossUsd.value * 1_000_000) / 1_000_000;
    const sig = await phoenixTrade.withdrawFromPhoenix(activeSession.value.keypair, amt);
    toast.success(`Moved $${amt.toFixed(2)} USDC to Shield`, 'Instant unwrap complete (~0.19% Ember fee).', sig);
    await load();
  } catch (e) {
    toast.error('Withdraw Failed', e instanceof Error ? e.message : String(e));
  } finally {
    withdrawBusy.value = false;
  }
}

const phxUnrealizedUsd = computed(() =>
  phxPositions.value.reduce((a, p) => a + Number(p.unrealized_pnl_usd || 0), 0),
);
const valueMicro = computed(
  () =>
    positions.value.reduce((a, p) => a + Number(p.valueUsd || p.payoutUsd || 0), 0) +
    Math.round((phxTotalUsd.value + phxUnrealizedUsd.value) * 1_000_000),
);
const pnlMicro = computed(
  () =>
    positions.value.reduce((a, p) => a + Number(p.unrealizedPnlUsd || 0), 0) +
    Math.round(phxUnrealizedUsd.value * 1_000_000),
);

useHead({ title: 'Portfolio · Janus' });
</script>

<template>
  <div class="pf">
    <h1>Portfolio</h1>

    <section v-if="!rootPubkey" class="locked">
      <div class="locked-copy">
        <p>Connect your wallet to view your Shield portfolio, or try the $0 Judge Demo on live Phoenix, Jupiter, and World books.</p>
        <div class="locked-links">
          <NuxtLink to="/perps">Phoenix Perps (115)</NuxtLink>
          <NuxtLink to="/predictions">World &amp; Jupiter Predictions</NuxtLink>
          <NuxtLink to="/proof">Privacy Proof</NuxtLink>
        </div>
      </div>
      <div class="locked-actions">
        <button type="button" class="soft pill" @click="startJudgeDemo">Try Judge Demo ($0)</button>
        <button type="button" class="btn-primary pill" @click="emit('open-connect')">Connect Wallet</button>
      </div>
    </section>
    <section v-else-if="!activeSession" class="locked">
      <p>Unlock your Shield to see balances and positions.</p>
      <button type="button" class="btn-primary pill" @click="emit('open-session')">Unlock Shield</button>
    </section>

    <template v-else>
      <section v-if="demoMode" class="demo-banner">
        <span>Judge Demo Mode ($0 · Simulated) · Real browser Shield + live market pricing.</span>
        <NuxtLink to="/proof" class="demo-link">View 19 live mainnet proofs</NuxtLink>
      </section>
      <section class="summary">
        <div class="tile hi">
          <span>Available (Shield)</span>
          <strong class="mono">${{ (vaultBalances?.usdc ?? 0).toFixed(2) }}</strong>
        </div>
        <div class="tile">
          <span>Positions &amp; Margin</span>
          <strong class="mono">{{ formatMicroUsd(valueMicro) }}</strong>
        </div>
        <div class="tile">
          <span>Unrealized P&amp;L</span>
          <strong class="mono" :class="pnlMicro >= 0 ? 'up' : 'down'">{{ formatMicroUsd(pnlMicro) }}</strong>
        </div>
        <div class="tile">
          <span>Gas</span>
          <strong class="mono">{{ (vaultBalances?.sol ?? 0).toFixed(4) }} SOL</strong>
        </div>
      </section>

      <section v-if="phxPositions.length || phxCrossUsd > 0" class="blk">
        <div class="blk-head">
          <h2>Phoenix Perps</h2>
          <div class="phx-bar">
            <span class="mono muted">Margin: ${{ phxCrossUsd.toFixed(2) }}</span>
            <button v-if="phxCrossUsd >= 1" type="button" class="retry" :disabled="withdrawBusy" @click="handleWithdrawMargin">
              {{ withdrawBusy ? 'Withdrawing…' : 'Move to Shield' }}
            </button>
          </div>
        </div>
        <div class="rows">
          <div v-for="p in phxPositions" :key="`${p.symbol}-${p.subaccount_index}`" class="prow">
            <PhoenixLogo :height="14" />
            <NuxtLink :to="perpPath(p.symbol)" class="pt sym">{{ p.symbol }}-PERP</NuxtLink>
            <span class="mono side" :class="p.side === 'long' ? 'up' : 'down'">{{ p.side.toUpperCase() }}</span>
            <span class="mono">{{ p.size_base }} @ {{ perpPrice(p.entry_price_usd) }}</span>
            <span class="mono val" :class="(p.unrealized_pnl_usd ?? 0) >= 0 ? 'up' : 'down'">
              {{ p.unrealized_pnl_usd !== null ? `${p.unrealized_pnl_usd >= 0 ? '+' : '−'}$${Math.abs(p.unrealized_pnl_usd).toFixed(2)}` : '—' }}
            </span>
            <button type="button" class="close-btn" @click="closeTarget = p">Close</button>
          </div>
        </div>
      </section>

      <section class="blk">
        <h2>Prediction Positions</h2>
        <p v-if="err" class="warn">{{ err }} <button type="button" class="retry" @click="load">Retry</button></p>
        <div v-if="loading && !positions.length && !phxPositions.length" class="rows">
          <UiSkeleton v-for="i in 3" :key="i" width="100%" height="52px" radius="12px" />
        </div>
        <UiStateBlock v-else-if="!positions.length && !phxPositions.length && !err" kind="empty" title="No Open Positions" description="Markets you trade show up here." />
        <p v-else-if="!positions.length" class="muted">No open prediction positions.</p>
        <div v-else class="rows">
          <button
            v-for="(p, i) in positions"
            :key="p.pubkey || i"
            type="button"
            class="prow"
            @click="p.eventId && navigateTo(eventPath({ venue: p.venue, event_id: p.eventId }))"
          >
            <VenueLogo :venue="p.venue" :size="16" />
            <span class="pt"><OutcomeName :text="p.marketMetadata?.title || 'Position'" /></span>
            <span class="mono side" :class="p.isYes ? 'up' : 'down'">{{ p.isYes ? 'YES' : 'NO' }}</span>
            <span class="mono">{{ Number(p.contracts ?? Number(p.contractsMicro || 0) / 1e6).toFixed(2) }} sh</span>
            <span class="mono val">{{ formatMicroUsd(p.valueUsd || p.payoutUsd || 0) }}</span>
          </button>
        </div>
      </section>

      <section v-if="pending.length" class="blk">
        <h2>Recent Orders</h2>
        <div class="rows">
          <a v-for="o in pending" :key="o.id" class="prow" :href="`https://solscan.io/tx/${o.signature}`" target="_blank" rel="noopener noreferrer">
            <span class="dot" :class="o.status" />
            <span class="pt">{{ o.action === 'buy' ? 'Buy' : 'Sell' }} {{ o.side.toUpperCase() }} · <OutcomeName :text="o.title" /></span>
            <span class="st">{{ o.status === 'confirming' ? 'Confirming' : o.status === 'confirmed' ? 'Confirmed' : o.status === 'failed' ? 'Failed' : 'Not Confirmed' }}</span>
          </a>
        </div>
      </section>
    </template>

    <UiConfirmModal
      :open="!!closeTarget"
      :title="closeTarget ? `Close ${closeTarget.symbol} ${closeTarget.side.toUpperCase()}?` : ''"
      :description="closeTarget ? `Market-close ${closeTarget.size_base} ${closeTarget.symbol} from your Shield. Released margin moves to your Phoenix balance.` : ''"
      confirm-label="Close Position"
      :danger="true"
      :busy="closeBusy"
      @confirm="confirmClose"
      @cancel="closeTarget = null"
    />
  </div>
</template>

<style scoped>
.pf {
  display: flex;
  flex-direction: column;
  gap: 20px;
  padding-top: 8px;
}
h1 {
  margin: 0;
  font-size: 26px;
  font-weight: 700;
  letter-spacing: -0.02em;
}
h2 {
  margin: 0 0 10px;
  font-size: 16px;
}
.blk-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
}
.blk-head h2 {
  margin: 0;
}
.phx-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 13px;
}
.muted {
  color: var(--jn-text-muted);
  font-size: 13px;
}
.sym {
  font-weight: 600;
  color: var(--jn-text);
  text-decoration: none;
}
.sym:hover {
  color: #c4b5fd;
}
.close-btn {
  padding: 5px 11px;
  border-radius: 8px;
  font-size: 12px;
  font-weight: 600;
  color: #f87171;
}
.locked {
  padding: 28px;
  border-radius: 20px;
  background:
    radial-gradient(80% 100% at 100% 0%, rgb(124 58 237 / 0.18), transparent 65%),
    linear-gradient(to bottom right, rgb(255 255 255 / 0.055) 0%, transparent 55%),
    #0a0a0a;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
}
.locked p {
  margin: 0;
  color: var(--jn-text-muted);
}
.locked-copy {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.locked-links {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  font-size: 13px;
}
.locked-links a {
  color: var(--jn-brand-text);
  font-weight: 600;
  text-decoration: none;
}
.locked-links a:hover {
  text-decoration: underline;
}
.locked-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}
.locked .soft {
  border: 1px solid var(--jn-edge);
  background: rgb(255 255 255 / 0.06);
  color: var(--jn-text);
  font-weight: 600;
  cursor: pointer;
}
.demo-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
  padding: 11px 16px;
  border-radius: 14px;
  background: rgb(251 191 36 / 0.1);
  border: 1px solid rgb(251 191 36 / 0.28);
  color: #fde68a;
  font-size: 13px;
}
.demo-link {
  color: #fff;
  font-weight: 600;
  text-decoration: underline;
}
.pill {
  height: 40px;
  padding: 0 18px;
  border-radius: 12px;
}
.summary {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 12px;
}
.tile {
  padding: 16px;
  border-radius: 18px;
  background: rgb(255 255 255 / 0.035);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.tile.hi {
  background:
    radial-gradient(100% 120% at 100% 0%, rgb(124 58 237 / 0.2), transparent 65%),
    linear-gradient(to bottom right, rgb(255 255 255 / 0.055) 0%, transparent 55%),
    #0a0a0a;
}
.tile span {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.tile strong {
  font-size: 22px;
}
.tile.hi strong {
  color: #4ade80;
}
.up {
  color: #4ade80;
}
.down {
  color: #f87171;
}
.rows {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.prow {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px;
  border: 0;
  border-radius: 14px;
  background: rgb(255 255 255 / 0.03);
  color: var(--jn-text);
  font-size: 14px;
  text-align: left;
  text-decoration: none;
  cursor: pointer;
}
.prow:hover {
  background: var(--jn-hover-faint);
}
.pt {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.val {
  min-width: 80px;
  text-align: right;
}
.st {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #fbbf24;
}
.dot.confirmed {
  background: #22c55e;
}
.dot.failed,
.dot.unconfirmed {
  background: #ef4444;
}
.warn {
  margin: 0 0 8px;
  font-size: 13px;
  color: #fbbf24;
}
.retry {
  border: 0;
  background: none;
  color: var(--jn-brand-text);
  font-weight: 600;
  cursor: pointer;
}
@media (max-width: 720px) {
  .summary {
    grid-template-columns: 1fr 1fr;
  }
}
</style>
