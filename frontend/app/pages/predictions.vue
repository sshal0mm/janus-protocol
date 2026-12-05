<script setup lang="ts">
import {
  Activity,
  ArrowUpRight,
  CheckCircle2,
  Compass,
  RefreshCw,
  Search,
  ShieldCheck,
} from 'lucide-vue-next';
import { computed, onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { formatMicroUsd, useSessionKey } from '../composables/useSessionKey';
import { signBase64TxWithKeypair } from '../composables/useSolanaWallet';

const emit = defineEmits<{ (e: 'open-session'): void }>();

const api = useJanusApi();
const { activeSession, vaultBalances, refreshVaultBalances } = useSessionKey();

const events = ref<any[]>([]);
const activeVenues = ref<string[]>(['jupiter_prediction']);
const search = ref('');
const selectedCategory = ref('all');
const selectedVenue = ref('all');
const loadingEvents = ref(false);
const expandedEvents = ref<Record<string, boolean>>({});

const selectedEvent = ref<any>(null);
const selectedMarket = ref<any>(null);
const orderbook = ref<any>(null);
const recentTrades = ref<any[]>([]);
const tradeAction = ref<'buy' | 'sell'>('buy');
const outcomeSide = ref<'yes' | 'no'>('yes');
const stakeUsd = ref(25);
const positions = ref<any[]>([]);

const executing = ref(false);
const busyPos = ref<string | null>(null);
const orderStatus = ref<string | null>(null);
const orderErr = ref<string | null>(null);

async function loadEvents() {
  loadingEvents.value = true;
  try {
    const res = await api.getPredictionEvents(
      24,
      selectedVenue.value === 'all' ? undefined : selectedVenue.value,
    );
    activeVenues.value = res.active_venues || ['jupiter_prediction'];
    events.value = res.events || [];
    if (!selectedEvent.value && events.value.length > 0) {
      selectEvent(events.value[0]);
    }
  } catch (err) {
    orderErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    loadingEvents.value = false;
  }
}

async function loadPositions() {
  if (!activeSession.value) {
    positions.value = [];
    return;
  }
  try {
    const res = await api.getPredictionPositions(activeSession.value.pubkey, 'jupiter_prediction');
    positions.value = Array.isArray(res?.data)
      ? res.data
      : Array.isArray(res?.positions)
        ? res.positions
        : [];
  } catch {
    positions.value = [];
  }
}

onMounted(() => {
  void loadEvents();
  void loadPositions();
});

watch(activeSession, () => {
  void loadPositions();
});

function selectEvent(ev: any, forcedMarket?: any, forcedSide?: 'yes' | 'no') {
  selectedEvent.value = ev;
  const open =
    forcedMarket ||
    ev.markets?.find((m: any) => m.status === 'open' || m.status === 'active') ||
    ev.markets?.[0] ||
    null;
  selectedMarket.value = open;
  if (forcedSide) outcomeSide.value = forcedSide;
  void loadMarketDetails();
}

async function loadMarketDetails() {
  if (!selectedMarket.value || !selectedEvent.value) return;
  const venue = selectedEvent.value.venue || 'jupiter_prediction';
  const marketId = selectedMarket.value.market_id;
  try {
    const [obRes, trRes] = await Promise.all([
      api.getPredictionOrderbook(venue, marketId),
      venue === 'jupiter_prediction'
        ? api.getPredictionTrades(venue, marketId).catch(() => ({ data: [] }))
        : Promise.resolve({ data: [] }),
    ]);
    orderbook.value = obRes;
    recentTrades.value = Array.isArray(trRes?.data) ? trRes.data.slice(0, 6) : [];
  } catch {
    orderbook.value = null;
    recentTrades.value = [];
  }
}

function toggleExpand(eventId: string) {
  expandedEvents.value = {
    ...expandedEvents.value,
    [eventId]: !expandedEvents.value[eventId],
  };
}

const categories = computed(() => {
  const set = new Set<string>(['all']);
  for (const e of events.value) {
    if (e.category) set.add(String(e.category).toLowerCase());
  }
  return Array.from(set).slice(0, 7);
});

const filteredEvents = computed(() => {
  const q = search.value.trim().toLowerCase();
  return events.value.filter((ev) => {
    if (selectedCategory.value !== 'all' && String(ev.category || '').toLowerCase() !== selectedCategory.value) {
      return false;
    }
    if (selectedVenue.value !== 'all' && ev.venue !== selectedVenue.value) {
      return false;
    }
    if (!q) return true;
    return (
      String(ev.title || '').toLowerCase().includes(q) ||
      ev.markets?.some((m: any) => String(m.title || '').toLowerCase().includes(q))
    );
  });
});

function yesPriceCents(market: any): number {
  const bps = market?.yes_ask_bps ?? market?.yes_bid_bps ?? 5000;
  return Math.max(1, Math.min(99, Math.round(Number(bps) / 100)));
}

function yesBidCents(market: any): number {
  const bps = market?.yes_bid_bps ?? market?.yes_ask_bps ?? 5000;
  return Math.max(1, Math.min(99, Math.round(Number(bps) / 100)));
}

function aggregateTopBids(levels: { price_cents: number; size: number }[] | undefined) {
  if (!levels?.length) return [];
  const byPrice = new Map<number, number>();
  for (const l of levels) {
    if (l.price_cents <= 0 || l.size <= 0) continue;
    byPrice.set(l.price_cents, (byPrice.get(l.price_cents) ?? 0) + l.size);
  }
  const sorted = Array.from(byPrice.entries())
    .sort((a, b) => b[0] - a[0])
    .slice(0, 5)
    .map(([price_cents, size]) => ({ price_cents, size }));
  const maxSize = sorted.reduce((m, r) => Math.max(m, r.size), 1);
  return sorted.map((r) => ({ ...r, depthPct: Math.round((r.size / maxSize) * 100) }));
}

const topYesBids = computed(() => aggregateTopBids(orderbook.value?.yes_levels));
const topNoBids = computed(() => aggregateTopBids(orderbook.value?.no_levels));

const spreadCents = computed(() => {
  if (!selectedMarket.value) return null;
  const ask = yesPriceCents(selectedMarket.value);
  const bid = yesBidCents(selectedMarket.value);
  return Math.max(0, ask - bid);
});

const selectedSharePriceCents = computed(() => {
  if (!selectedMarket.value) return 50;
  const yc = yesPriceCents(selectedMarket.value);
  return outcomeSide.value === 'yes' ? yc : Math.max(1, 100 - yc);
});

const impliedWinUsd = computed(() => {
  if (!selectedMarket.value || stakeUsd.value <= 0) return 0;
  return (stakeUsd.value * 100) / selectedSharePriceCents.value;
});

const roiPct = computed(() => {
  if (!stakeUsd.value || stakeUsd.value <= 0) return 0;
  return ((impliedWinUsd.value - stakeUsd.value) / stakeUsd.value) * 100;
});

const matchingPosition = computed(() => {
  if (!selectedMarket.value || !positions.value.length) return null;
  return (
    positions.value.find(
      (p) =>
        p.marketId === selectedMarket.value.market_id ||
        p.marketPubkey === selectedMarket.value.market_id,
    ) ?? null
  );
});

const stakeBelowMinimum = computed(
  () => tradeAction.value === 'buy' && Number(stakeUsd.value || 0) < 5,
);

async function handleSubmitTicket() {
  orderStatus.value = null;
  orderErr.value = null;
  if (!activeSession.value) {
    emit('open-session');
    return;
  }
  if (!selectedMarket.value || !selectedEvent.value) return;

  if (tradeAction.value === 'buy' && Number(stakeUsd.value || 0) < 5) {
    orderErr.value = 'Minimum buy order on Jupiter Prediction is $5.00 USDC.';
    return;
  }
  if (tradeAction.value === 'sell' && !matchingPosition.value) {
    orderErr.value = 'No open position found for this outcome in Janus Vault.';
    return;
  }

  executing.value = true;
  try {
    const venue = selectedEvent.value.venue || 'jupiter_prediction';
    if (tradeAction.value === 'sell' && matchingPosition.value) {
      await handleClosePos(matchingPosition.value);
      return;
    }

    const outputMint =
      outcomeSide.value === 'yes' ? selectedMarket.value.yes_mint : selectedMarket.value.no_mint;

    const built = await api.buildPredictionOrder({
      venue,
      owner_pubkey: activeSession.value.pubkey,
      market_id: selectedMarket.value.market_id,
      is_yes: outcomeSide.value === 'yes',
      is_buy: true,
      deposit_amount_micro: Math.round(stakeUsd.value * 1_000_000),
      output_mint: outputMint || undefined,
    });

    const signedB64 = signBase64TxWithKeypair(
      built.transaction_base64,
      activeSession.value.keypair,
      Boolean(built.requires_partial_sign),
    );

    const execRes = await api.executePredictionOrder({
      venue,
      signed_transaction_base64: signedB64,
      context: built.execution_context,
    });

    orderStatus.value = `Executed shielded order${execRes.signature ? `: ${execRes.signature}` : ''}`;
    void refreshVaultBalances(api.getWalletBalances);
    void loadPositions();
  } catch (err) {
    orderErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    executing.value = false;
  }
}

async function handleClosePos(pos: any) {
  if (!activeSession.value) return;
  const posKey = pos.pubkey || pos.positionPubkey || pos.mint;
  if (!posKey) return;
  busyPos.value = posKey;
  orderErr.value = null;
  orderStatus.value = null;
  try {
    const venue = pos.venue || selectedEvent.value?.venue || 'jupiter_prediction';
    const built = await api.closePredictionPosition({
      venue,
      owner_pubkey: activeSession.value.pubkey,
      position_pubkey: posKey,
      amount_micro: pos.contractsMicro ? Number(pos.contractsMicro) : undefined,
    });
    const signedB64 = signBase64TxWithKeypair(
      built.transaction_base64,
      activeSession.value.keypair,
      Boolean(built.requires_partial_sign),
    );
    const res = await api.executePredictionOrder({
      venue,
      signed_transaction_base64: signedB64,
      context: built.execution_context,
    });
    orderStatus.value = `Sold position${res.signature ? `: ${res.signature}` : ''}`;
    void refreshVaultBalances(api.getWalletBalances);
    await loadPositions();
  } catch (err) {
    orderErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    busyPos.value = null;
  }
}

async function handleClaimPos(pos: any) {
  if (!activeSession.value) return;
  const posKey = pos.pubkey || pos.positionPubkey;
  if (!posKey) return;
  busyPos.value = posKey;
  orderErr.value = null;
  orderStatus.value = null;
  try {
    const venue = pos.venue || 'jupiter_prediction';
    const built = await api.claimPredictionPayout({
      venue,
      owner_pubkey: activeSession.value.pubkey,
      position_pubkey: posKey,
    });
    const signedB64 = signBase64TxWithKeypair(
      built.transaction_base64,
      activeSession.value.keypair,
      Boolean(built.requires_partial_sign),
    );
    const res = await api.executePredictionOrder({
      venue,
      signed_transaction_base64: signedB64,
      context: built.execution_context,
    });
    orderStatus.value = `Claimed winning $1 payout${res.signature ? `: ${res.signature}` : ''}`;
    void refreshVaultBalances(api.getWalletBalances);
    await loadPositions();
  } catch (err) {
    orderErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    busyPos.value = null;
  }
}
</script>

<template>
  <div class="pred-layout">
    <section class="filter-bar panel">
      <div class="search-wrap">
        <Search :size="15" class="search-icon text-dim" />
        <input
          v-model="search"
          type="search"
          class="search-input"
          placeholder="Search prediction markets (macro, sports, crypto, policy)..."
        />
      </div>

      <div class="filter-controls">
        <div class="segmented">
          <button
            v-for="cat in categories"
            :key="cat"
            type="button"
            :class="{ active: selectedCategory === cat }"
            @click="selectedCategory = cat"
          >
            {{ cat.charAt(0).toUpperCase() + cat.slice(1) }}
          </button>
        </div>

        <div class="segmented">
          <button type="button" :class="{ active: selectedVenue === 'all' }" @click="selectedVenue = 'all'">
            All Venues
          </button>
          <button
            v-for="v in activeVenues"
            :key="v"
            type="button"
            :class="{ active: selectedVenue === v }"
            @click="selectedVenue = v"
          >
            {{ v === 'jupiter_prediction' ? 'Jupiter Prediction' : 'World' }}
          </button>
        </div>
      </div>
    </section>

    <div class="pred-grid">
      <section class="events-column" aria-label="Prediction Markets">
        <div v-if="loadingEvents && events.length === 0" class="panel empty-box text-muted">
          Loading live Solana prediction markets...
        </div>

        <article
          v-for="ev in filteredEvents"
          :key="ev.event_id"
          class="event-card panel"
          :class="{ selected: selectedEvent?.event_id === ev.event_id }"
          @click="selectEvent(ev)"
        >
          <div class="event-top">
            <img
              v-if="ev.image_url"
              :src="ev.image_url"
              :alt="ev.title"
              class="event-thumb"
              loading="lazy"
            />
            <div v-else class="event-thumb-fallback">
              <Compass :size="18" class="text-purple" />
            </div>

            <div class="event-head-copy">
              <h2 class="event-title">{{ ev.title }}</h2>
              <div class="event-meta text-xs text-dim">
                <span class="venue-chip">{{ ev.venue === 'jupiter_prediction' ? 'Jupiter' : 'World' }}</span>
                <span>{{ ev.category }}</span>
                <span class="mono">{{ formatMicroUsd(ev.volume_micro_usd || 0) }} Vol.</span>
              </div>
            </div>
          </div>

          <div class="outcomes-list" v-if="ev.markets?.length">
            <div
              v-for="m in expandedEvents[ev.event_id] ? ev.markets : ev.markets.slice(0, 3)"
              :key="m.market_id"
              class="outcome-row"
              :class="{ 'outcome-selected': selectedMarket?.market_id === m.market_id }"
              @click.stop="selectEvent(ev, m)"
            >
              <div class="outcome-main">
                <div class="outcome-top-line">
                  <span class="outcome-name">{{ m.title }}</span>
                  <span class="mono outcome-pct">{{ yesPriceCents(m) }}%</span>
                </div>
                <div class="prob-bar">
                  <div class="prob-fill" :style="{ width: `${yesPriceCents(m)}%` }" />
                </div>
              </div>

              <div class="outcome-btns mono">
                <button
                  type="button"
                  class="btn-chip-yes"
                  @click.stop="selectEvent(ev, m, 'yes')"
                >
                  Yes {{ yesPriceCents(m) }}¢
                </button>
                <button
                  type="button"
                  class="btn-chip-no"
                  @click.stop="selectEvent(ev, m, 'no')"
                >
                  No {{ 100 - yesPriceCents(m) }}¢
                </button>
              </div>
            </div>

            <button
              v-if="ev.markets.length > 3"
              type="button"
              class="expand-btn text-xs"
              @click.stop="toggleExpand(ev.event_id)"
            >
              {{
                expandedEvents[ev.event_id]
                  ? 'Show fewer outcomes'
                  : `+${ev.markets.length - 3} more outcomes`
              }}
            </button>
          </div>
        </article>
      </section>

      <aside class="ticket-column" aria-label="Binary Orderbook and Ticket">
        <div class="panel ticket-box sticky-ticket" v-if="selectedMarket">
          <div class="row-between">
            <span class="status-pill-purple">
              <ShieldCheck :size="12" />
              Shielded Execution
            </span>
            <span class="mono text-xs text-dim">
              Vault USDC: {{ activeSession && vaultBalances ? `$${vaultBalances.usdc.toFixed(2)}` : '--' }}
            </span>
          </div>

          <h2 class="ticket-title">{{ selectedEvent?.title }}</h2>
          <div class="text-accent market-sub">{{ selectedMarket.title }}</div>

          <div class="segmented outcome-toggle">
            <button
              type="button"
              :class="{ active: tradeAction === 'buy' }"
              @click="tradeAction = 'buy'"
            >
              Buy
            </button>
            <button
              type="button"
              :class="{ active: tradeAction === 'sell' }"
              @click="tradeAction = 'sell'"
            >
              Sell
            </button>
          </div>

          <div class="segmented outcome-toggle">
            <button
              type="button"
              :class="outcomeSide === 'yes' ? 'active-long' : ''"
              @click="outcomeSide = 'yes'"
            >
              Yes {{ yesPriceCents(selectedMarket) }}¢
            </button>
            <button
              type="button"
              :class="outcomeSide === 'no' ? 'active-short' : ''"
              @click="outcomeSide = 'no'"
            >
              No {{ 100 - yesPriceCents(selectedMarket) }}¢
            </button>
          </div>

          <label v-if="tradeAction === 'buy'" class="field">
            <span>Amount (USDC)</span>
            <input v-model.number="stakeUsd" type="number" min="5" step="5" class="mono" />
          </label>
          <p v-if="stakeBelowMinimum" class="text-short text-xs inline-warn">
            Minimum prediction order on Jupiter is $5.00 USDC.
          </p>

          <div v-if="tradeAction === 'buy'" class="segmented quick-amounts">
            <button v-for="amt in [10, 25, 50, 100]" :key="amt" type="button" @click="stakeUsd = amt">
              ${{ amt }}
            </button>
          </div>

          <div class="payout-band">
            <div class="row-between">
              <span class="text-muted">Avg Price</span>
              <span class="mono">{{ selectedSharePriceCents }}¢</span>
            </div>
            <div class="row-between">
              <span class="text-muted">Est. Shares ($1 payout)</span>
              <strong class="mono">{{ impliedWinUsd.toFixed(2) }}</strong>
            </div>
            <div class="row-between">
              <span class="text-muted">Potential Return</span>
              <strong class="mono text-long">
                ${{ impliedWinUsd.toFixed(2) }} (+{{ roiPct.toFixed(0) }}%)
              </strong>
            </div>
          </div>

          <button
            type="button"
            class="full-cta"
            :class="!activeSession ? 'btn-purple' : outcomeSide === 'yes' ? 'btn-long' : 'btn-short'"
            :disabled="executing || stakeBelowMinimum"
            @click="handleSubmitTicket"
          >
            {{
              !activeSession
                ? 'Unlock Janus Vault to Trade'
                : executing
                  ? 'Signing & Dispatching...'
                  : tradeAction === 'sell'
                    ? 'Sell Open Position'
                    : `Buy ${outcomeSide.toUpperCase()} ($${Number(stakeUsd || 0).toFixed(2)})`
            }}
          </button>

          <p v-if="orderStatus" class="text-long status-line mono">{{ orderStatus }}</p>
          <p v-if="orderErr" class="text-short status-line">{{ orderErr }}</p>

          <div class="ob-section" v-if="orderbook">
            <div class="ob-head text-dim text-xs">
              <span>Orderbook Depth</span>
              <span class="mono">Spread: {{ spreadCents ?? '--' }}¢</span>
            </div>
            <div class="ob-cols mono">
              <div>
                <div class="text-long ob-col-title">YES Bids</div>
                <div v-for="(lvl, idx) in topYesBids" :key="idx" class="ob-row">
                  <div class="ob-bar ob-bar-yes" :style="{ width: `${lvl.depthPct}%` }" />
                  <span class="ob-cell">{{ lvl.price_cents }}¢</span>
                  <span class="ob-cell text-muted">{{ Number(lvl.size).toLocaleString() }}</span>
                </div>
              </div>
              <div>
                <div class="text-short ob-col-title">NO Bids</div>
                <div v-for="(lvl, idx) in topNoBids" :key="idx" class="ob-row">
                  <div class="ob-bar ob-bar-no" :style="{ width: `${lvl.depthPct}%` }" />
                  <span class="ob-cell">{{ lvl.price_cents }}¢</span>
                  <span class="ob-cell text-muted">{{ Number(lvl.size).toLocaleString() }}</span>
                </div>
              </div>
            </div>
          </div>

          <div class="ob-section" v-if="recentTrades.length > 0">
            <div class="ob-head text-dim text-xs">
              <span class="row-inline"><Activity :size="12" /> Recent On-Chain Fills</span>
              <span class="mono">{{ recentTrades.length }}</span>
            </div>
            <div v-for="(tr, i) in recentTrades.slice(0, 4)" :key="i" class="ob-row mono text-xs">
              <span :class="tr.side === 'yes' ? 'text-long' : 'text-short'">
                {{ String(tr.action || 'trade').toUpperCase() }} {{ String(tr.side || '').toUpperCase() }}
              </span>
              <span class="text-muted">
                ${{ (Number(tr.amountUsd || 0) / 1_000_000).toFixed(2) }} @
                {{ Math.round(Number(tr.priceUsd || 500_000) / 10_000) }}¢
              </span>
            </div>
          </div>
        </div>

        <div class="panel pos-box" v-if="activeSession">
          <div class="row-between">
            <strong>Janus Vault Positions ({{ positions.length }})</strong>
            <button type="button" class="mini-btn" @click="loadPositions">
              <RefreshCw :size="12" /> Sync
            </button>
          </div>
          <p v-if="positions.length === 0" class="text-muted empty-pos">
            No outcome shares held on Janus Vault #{{ activeSession.index }}.
          </p>
          <div v-else class="pos-list">
            <div v-for="(pos, idx) in positions" :key="pos.pubkey || idx" class="pos-item">
              <div class="row-between">
                <span class="pos-title">{{ pos.marketMetadata?.title || pos.marketId || 'Outcome Share' }}</span>
                <span :class="pos.isYes ? 'text-long' : 'text-short'" class="mono text-xs">
                  {{ pos.isYes ? 'YES' : 'NO' }}
                </span>
              </div>
              <div class="row-between mono text-xs text-muted">
                <span>
                  {{ pos.contracts || (Number(pos.contractsMicro || 0) / 1_000_000).toFixed(2) }} shares
                </span>
                <span>Value: {{ formatMicroUsd(pos.valueUsd || pos.payoutUsd || 0) }}</span>
              </div>
              <div class="pos-actions">
                <button
                  type="button"
                  class="mini-btn"
                  :disabled="busyPos === (pos.pubkey || pos.positionPubkey)"
                  @click="handleClosePos(pos)"
                >
                  Sell
                </button>
                <button
                  v-if="pos.claimable"
                  type="button"
                  class="btn-primary mini-btn"
                  :disabled="busyPos === (pos.pubkey || pos.positionPubkey)"
                  @click="handleClaimPos(pos)"
                >
                  <CheckCircle2 :size="12" /> Claim $1
                </button>
                <a
                  v-if="pos.pubkey"
                  :href="`https://solscan.io/account/${pos.pubkey}`"
                  target="_blank"
                  rel="noopener noreferrer"
                  class="text-accent text-xs row-inline"
                >
                  Explorer <ArrowUpRight :size="11" />
                </a>
              </div>
            </div>
          </div>
        </div>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.pred-layout {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.filter-bar {
  padding: 12px 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}

.search-wrap {
  position: relative;
  flex: 1 1 250px;
  min-width: 0;
  max-width: 400px;
}

.search-icon {
  position: absolute;
  left: 11px;
  top: 50%;
  transform: translateY(-50%);
  pointer-events: none;
}

.search-input {
  padding-left: 34px;
}

.filter-controls {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  max-width: 100%;
}

.filter-controls .segmented {
  flex-wrap: wrap;
  max-width: 100%;
}

.pred-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 390px;
  gap: 14px;
  align-items: start;
}

.events-column {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
  gap: 12px;
}

.event-card {
  padding: 16px;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 12px;
  transition: border-color 160ms ease-out, transform 140ms ease-out;
}

.event-card:hover {
  border-color: var(--border-strong);
  transform: translateY(-1px);
}

.event-card.selected {
  border-color: rgba(22, 255, 147, 0.45);
}

.event-top {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}

.event-thumb,
.event-thumb-fallback {
  width: 42px;
  height: 42px;
  border-radius: 10px;
  object-fit: cover;
  flex-shrink: 0;
  background: var(--bg-input);
  border: 1px solid var(--border-subtle);
}

.event-thumb-fallback {
  display: flex;
  align-items: center;
  justify-content: center;
}

.event-head-copy {
  min-width: 0;
  flex: 1;
}

.event-title {
  margin: 0;
  font-size: 0.94rem;
  font-weight: 600;
  line-height: 1.35;
}

.event-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  margin-top: 5px;
}

.venue-chip {
  padding: 1px 7px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.06);
  color: var(--ink-secondary);
}

.outcomes-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.outcome-row {
  padding: 8px 10px;
  border-radius: 10px;
  background: rgba(255, 255, 255, 0.025);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.outcome-selected {
  background: rgba(22, 255, 147, 0.08);
  outline: 1px solid rgba(22, 255, 147, 0.35);
}

.outcome-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.outcome-top-line {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  font-size: var(--text-sm);
}

.outcome-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.outcome-pct {
  color: var(--ink-primary);
  font-weight: 600;
}

.prob-bar {
  height: 4px;
  width: 100%;
  border-radius: 999px;
  background: rgba(251, 113, 133, 0.25);
  overflow: hidden;
}

.prob-fill {
  height: 100%;
  background: linear-gradient(90deg, #A63EFF 0%, #16FF93 100%);
  border-radius: 999px;
}

.outcome-btns {
  display: flex;
  gap: 5px;
  flex-shrink: 0;
}

.btn-chip-yes,
.btn-chip-no {
  padding: 4px 8px;
  font-size: var(--text-xs);
  border-radius: 7px;
  font-weight: 600;
}

.btn-chip-yes {
  background: var(--signal-long-dim);
  color: var(--signal-long);
  border-color: rgba(22, 255, 147, 0.25);
}

.btn-chip-no {
  background: var(--signal-short-dim);
  color: var(--signal-short);
  border-color: rgba(251, 113, 133, 0.25);
}

.expand-btn {
  align-self: flex-start;
  background: transparent;
  border: none;
  color: var(--accent-purple-light);
  padding: 2px 4px;
}

.ticket-column {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.sticky-ticket {
  position: sticky;
  top: 72px;
}

.ticket-box,
.pos-box {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.ticket-title {
  margin: 0;
  font-size: 1.02rem;
  line-height: 1.35;
}

.market-sub {
  font-size: var(--text-sm);
  font-weight: 500;
}

.outcome-toggle,
.quick-amounts {
  width: 100%;
}

.outcome-toggle > button,
.quick-amounts > button {
  flex: 1;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.inline-warn {
  margin: -4px 0 0;
}

.payout-band {
  border-top: 1px solid var(--border-subtle);
  padding-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: var(--text-sm);
}

.row-between {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
}

.row-inline {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.full-cta {
  width: 100%;
  padding: 11px 16px;
  border-radius: 10px;
}

.status-line,
.empty-pos {
  margin: 0;
  font-size: var(--text-sm);
  word-break: break-word;
}

.ob-section {
  border-top: 1px solid var(--border-subtle);
  padding-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 7px;
  font-size: var(--text-sm);
}

.ob-head {
  display: flex;
  justify-content: space-between;
}

.ob-cols {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.ob-col-title {
  margin-bottom: 4px;
  font-size: var(--text-xs);
}

.ob-row {
  position: relative;
  display: flex;
  justify-content: space-between;
  padding: 3px 6px;
  border-radius: 5px;
  overflow: hidden;
  font-size: var(--text-xs);
}

.ob-bar {
  position: absolute;
  top: 0;
  bottom: 0;
  right: 0;
  pointer-events: none;
}

.ob-bar-yes {
  background: rgba(22, 255, 147, 0.12);
}

.ob-bar-no {
  background: rgba(251, 113, 133, 0.14);
}

.ob-cell {
  position: relative;
  z-index: 1;
}

.pos-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.pos-item {
  border-top: 1px solid var(--border-subtle);
  padding-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.pos-title {
  font-size: var(--text-sm);
  font-weight: 500;
}

.pos-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 4px 10px;
  font-size: var(--text-xs);
}

.empty-box {
  padding: 24px;
}

@media (max-width: 980px) {
  .pred-grid {
    grid-template-columns: 1fr;
  }
  .events-column {
    grid-template-columns: 1fr;
  }
  .ticket-column {
    order: -1;
  }
  .sticky-ticket {
    position: static;
  }
}
</style>
