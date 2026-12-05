<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { formatMicroUsd, useSessionKey } from '../composables/useSessionKey';
import { signBase64TxWithKeypair } from '../composables/useSolanaWallet';

const emit = defineEmits<{ (e: 'open-session'): void }>();

const api = useJanusApi();
const { activeSession } = useSessionKey();

const events = ref<any[]>([]);
const activeVenues = ref<string[]>(['jupiter_prediction']);
const search = ref('');
const selectedCategory = ref('all');
const selectedVenue = ref('all');
const loadingEvents = ref(false);

const selectedEvent = ref<any>(null);
const selectedMarket = ref<any>(null);
const orderbook = ref<any>(null);
const outcomeSide = ref<'yes' | 'no'>('yes');
const stakeUsd = ref(25);
const positions = ref<any[]>([]);

const executing = ref(false);
const orderStatus = ref<string | null>(null);
const orderErr = ref<string | null>(null);

async function loadEvents() {
  loadingEvents.value = true;
  try {
    const res = await api.getPredictionEvents(24, selectedVenue.value === 'all' ? undefined : selectedVenue.value);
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
    positions.value = Array.isArray(res?.data) ? res.data : Array.isArray(res?.positions) ? res.positions : [];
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

function selectEvent(ev: any) {
  selectedEvent.value = ev;
  const open = ev.markets?.find((m: any) => m.status === 'open' || m.status === 'active') || ev.markets?.[0] || null;
  selectedMarket.value = open;
  void loadOrderbook();
}

function selectMarket(m: any) {
  selectedMarket.value = m;
  void loadOrderbook();
}

async function loadOrderbook() {
  if (!selectedMarket.value || !selectedEvent.value) return;
  try {
    orderbook.value = await api.getPredictionOrderbook(
      selectedEvent.value.venue || 'jupiter_prediction',
      selectedMarket.value.market_id,
    );
  } catch {
    orderbook.value = null;
  }
}

const categories = computed(() => {
  const set = new Set<string>(['all']);
  for (const e of events.value) {
    if (e.category) set.add(String(e.category).toLowerCase());
  }
  return Array.from(set).slice(0, 6);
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

function aggregateTopBids(levels: { price_cents: number; size: number }[] | undefined) {
  if (!levels?.length) return [];
  const byPrice = new Map<number, number>();
  for (const l of levels) {
    if (l.price_cents <= 0 || l.size <= 0) continue;
    byPrice.set(l.price_cents, (byPrice.get(l.price_cents) ?? 0) + l.size);
  }
  return Array.from(byPrice.entries())
    .sort((a, b) => b[0] - a[0])
    .slice(0, 5)
    .map(([price_cents, size]) => ({ price_cents, size }));
}

const topYesBids = computed(() => aggregateTopBids(orderbook.value?.yes_levels));
const topNoBids = computed(() => aggregateTopBids(orderbook.value?.no_levels));

const impliedWinUsd = computed(() => {
  if (!selectedMarket.value || stakeUsd.value <= 0) return 0;
  const yc = yesPriceCents(selectedMarket.value);
  const priceCents = outcomeSide.value === 'yes' ? yc : Math.max(1, 100 - yc);
  return (stakeUsd.value * 100) / priceCents;
});

async function handleBuyOutcome() {
  orderStatus.value = null;
  orderErr.value = null;
  if (!activeSession.value) {
    emit('open-session');
    return;
  }
  if (!selectedMarket.value || !selectedEvent.value) return;
  if (stakeUsd.value < 5) {
    orderErr.value = 'Minimum prediction order is $5.00 USDC.';
    return;
  }

  executing.value = true;
  try {
    const venue = selectedEvent.value.venue || 'jupiter_prediction';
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

    orderStatus.value = `Order submitted on ${venue}${execRes.signature ? `: ${execRes.signature}` : ''}`;
    void loadPositions();
  } catch (err) {
    orderErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    executing.value = false;
  }
}
</script>

<template>
  <div class="pred-layout">
    <section class="filter-bar panel">
      <input
        v-model="search"
        type="search"
        class="search-input"
        placeholder="Search markets (Fed rates, elections, sports, crypto)..."
      />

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
            <div>
              <h2 class="event-title">{{ ev.title }}</h2>
              <div class="event-meta text-dim">
                <span>{{ ev.venue === 'jupiter_prediction' ? 'Jupiter' : 'World' }}</span>
                <span>{{ ev.category }}</span>
                <span class="mono">Vol {{ formatMicroUsd(ev.volume_micro_usd || 0) }}</span>
              </div>
            </div>
          </div>

          <div class="outcomes-list" v-if="ev.markets?.length">
            <div
              v-for="m in ev.markets.slice(0, 3)"
              :key="m.market_id"
              class="outcome-row"
              :class="{ 'outcome-selected': selectedMarket?.market_id === m.market_id }"
              @click.stop="selectEvent(ev); selectMarket(m)"
            >
              <span class="outcome-name">{{ m.title }}</span>
              <div class="outcome-odds mono">
                <span class="text-long">Yes {{ yesPriceCents(m) }}¢</span>
                <span class="text-short">No {{ 100 - yesPriceCents(m) }}¢</span>
              </div>
            </div>
          </div>
        </article>
      </section>

      <aside class="ticket-column" aria-label="Binary Orderbook and Ticket">
        <div class="panel ticket-box" v-if="selectedMarket">
          <h2 class="ticket-title">{{ selectedEvent?.title }}</h2>
          <div class="text-brass market-sub">{{ selectedMarket.title }}</div>

          <div class="segmented outcome-toggle">
            <button
              type="button"
              :class="outcomeSide === 'yes' ? 'active-long' : ''"
              @click="outcomeSide = 'yes'"
            >
              Buy Yes {{ yesPriceCents(selectedMarket) }}¢
            </button>
            <button
              type="button"
              :class="outcomeSide === 'no' ? 'active-short' : ''"
              @click="outcomeSide = 'no'"
            >
              Buy No {{ 100 - yesPriceCents(selectedMarket) }}¢
            </button>
          </div>

          <label class="field">
            <span>Stake Amount (USDC, min $5.00)</span>
            <input v-model.number="stakeUsd" type="number" min="5" step="5" class="mono" />
          </label>

          <div class="segmented quick-amounts">
            <button v-for="amt in [10, 25, 50, 100]" :key="amt" type="button" @click="stakeUsd = amt">
              ${{ amt }}
            </button>
          </div>

          <div class="payout-box">
            <div class="row-between">
              <span class="text-muted">Pay from Ghost Wallet</span>
              <strong class="mono">${{ Number(stakeUsd || 0).toFixed(2) }}</strong>
            </div>
            <div class="row-between">
              <span class="text-muted">To Win ($1 / winning share)</span>
              <strong class="mono text-long">${{ impliedWinUsd.toFixed(2) }}</strong>
            </div>
            <div class="row-between">
              <span class="text-muted">Signer Mode</span>
              <span class="mono">{{ selectedEvent?.venue === 'world' ? 'Partial + Lander' : 'Ghost_N Atomic' }}</span>
            </div>
          </div>

          <button
            type="button"
            class="full-cta"
            :class="!activeSession ? 'btn-primary' : outcomeSide === 'yes' ? 'btn-long' : 'btn-short'"
            :disabled="executing"
            @click="handleBuyOutcome"
          >
            {{
              !activeSession
                ? 'Unlock Incognito Session to Bet'
                : executing
                  ? 'Building & Signing...'
                  : `Buy Incognito ${outcomeSide.toUpperCase()} ($${Number(stakeUsd || 0).toFixed(2)})`
            }}
          </button>

          <p v-if="orderStatus" class="text-long status-line mono">{{ orderStatus }}</p>
          <p v-if="orderErr" class="text-short status-line">{{ orderErr }}</p>

          <div class="ob-section" v-if="orderbook">
            <div class="ob-head text-dim">
              <span>Live L2 Orderbook ({{ selectedEvent?.venue === 'world' ? 'World' : 'Jupiter' }})</span>
              <span class="mono">{{ orderbook.yes_levels?.length || 0 }}Y / {{ orderbook.no_levels?.length || 0 }}N</span>
            </div>
            <div class="ob-cols mono">
              <div>
                <div class="text-long ob-col-title">YES Bids</div>
                <div v-for="(lvl, idx) in topYesBids" :key="idx" class="ob-row">
                  <span>{{ lvl.price_cents }}¢</span>
                  <span class="text-muted">{{ lvl.size }}</span>
                </div>
              </div>
              <div>
                <div class="text-short ob-col-title">NO Bids</div>
                <div v-for="(lvl, idx) in topNoBids" :key="idx" class="ob-row">
                  <span>{{ lvl.price_cents }}¢</span>
                  <span class="text-muted">{{ lvl.size }}</span>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div class="panel pos-box" v-if="activeSession">
          <div class="row-between">
            <strong>Session Outcome Positions</strong>
            <button type="button" @click="loadPositions">Refresh</button>
          </div>
          <p v-if="positions.length === 0" class="text-muted empty-pos">
            No prediction positions on Session #{{ activeSession.index }}.
          </p>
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
  padding: 12px 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}

.search-input {
  min-width: 0;
  width: 280px;
  max-width: 100%;
  flex: 1 1 240px;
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
  grid-template-columns: minmax(0, 1fr) 380px;
  gap: 12px;
  align-items: start;
}

.events-column {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
  gap: 12px;
}

.event-card {
  padding: 14px;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 10px;
  transition: border-color 160ms ease-out;
}

.event-card:hover {
  border-color: var(--border-strong);
}

.event-card.selected {
  border-color: var(--accent-brass);
}

.event-title {
  margin: 0;
  font-size: var(--text-body);
  font-weight: 600;
}

.event-meta {
  display: flex;
  gap: 12px;
  margin-top: 4px;
  font-size: var(--text-sm);
}

.outcomes-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.outcome-row {
  background: var(--bg-canvas);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 7px 10px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: var(--text-sm);
}

.outcome-selected {
  border-color: var(--accent-brass);
}

.outcome-odds {
  display: flex;
  gap: 10px;
  flex-shrink: 0;
}

.ticket-column {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.ticket-box, .pos-box {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.ticket-title {
  margin: 0;
  font-size: var(--text-heading);
}

.market-sub {
  font-size: var(--text-sm);
  font-weight: 500;
}

.outcome-toggle, .quick-amounts {
  width: 100%;
}

.outcome-toggle > button, .quick-amounts > button {
  flex: 1;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.payout-box {
  background: var(--bg-canvas);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 10px 12px;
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

.full-cta {
  width: 100%;
  padding: 11px 16px;
}

.status-line, .empty-pos {
  margin: 0;
  font-size: var(--text-sm);
  word-break: break-word;
}

.ob-section {
  border-top: 1px solid var(--border-subtle);
  padding-top: 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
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
}

.ob-row {
  display: flex;
  justify-content: space-between;
  padding: 2px 0;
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
}
</style>
