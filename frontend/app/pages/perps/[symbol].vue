<script setup lang="ts">
import MIcon from '../../components/ui/MIcon.vue';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import PhoenixChart from '../../components/perps/PhoenixChart.vue';
import PerpLogo from '../../components/perps/PerpLogo.vue';
import PerpMarketCard from '../../components/perps/PerpMarketCard.vue';
import RelatedMarketCard from '../../components/perps/RelatedMarketCard.vue';
import PerpOrderBook from '../../components/perps/PerpOrderBook.vue';
import PhoenixLogo from '../../components/perps/PhoenixLogo.vue';
import PhoenixTicket, { type TicketOrder } from '../../components/perps/PhoenixTicket.vue';
import PredComments from '../../components/predictions/PredComments.vue';
import UiConfirmModal from '../../components/ui/UiConfirmModal.vue';
import UiSkeleton from '../../components/ui/UiSkeleton.vue';
import { useJanusApi, type PhoenixPosition } from '../../composables/useJanusApi';
import { usePerpFavorites } from '../../composables/usePerpFavorites';
import { usePhoenixTrade } from '../../composables/usePhoenixTrade';
import { useJudgeDemo } from '../../composables/useJudgeDemo';
import { useSessionKey } from '../../composables/useSessionKey';
import { useToast } from '../../composables/useToast';
import {
  PERP_CLASS_LABEL,
  compactUsd,
  perpClass,
  perpPath,
  perpPrice,
  usePhoenixPerps,
  useSparks,
} from '../../composables/usePhoenixPerps';

const emit = defineEmits<{ (e: 'open-connect'): void; (e: 'open-session'): void }>();
const route = useRoute();
const router = useRouter();
const { isFavorite, toggleFavorite } = usePerpFavorites();
const starred = computed(() => isFavorite(routeSymbol.value));
const api = useJanusApi();

const routeSymbol = computed(() => String(route.params.symbol || '').toUpperCase());
// Market URLs are always capitals (/perps/BTC); old lower-case links are swapped in place.
watch(
  () => route.params.symbol,
  (raw) => {
    const sym = String(raw || '');
    if (sym && sym !== sym.toUpperCase()) void router.replace({ path: perpPath(sym), query: route.query, hash: route.hash });
  },
  { immediate: true },
);
const symbolRef = ref<string | null>(null);
const { markets, bySymbol, loaded, book } = usePhoenixPerps(symbolRef);

// Phoenix symbols are mostly upper case, but a few are not (kPEPE, kBONK): match case-insensitively.
const market = computed(() => markets.value.find((m) => m.symbol.toUpperCase() === routeSymbol.value) ?? null);
watch(market, (m) => (symbolRef.value = m?.symbol ?? null), { immediate: true });
const notFound = computed(() => loaded.value && markets.value.length > 0 && !market.value);

const up = computed(() => (market.value?.change_24h_pct ?? 0) >= 0);
const absChange = computed(() => {
  const m = market.value;
  return m && m.mark_price !== null && m.prev_day_price !== null ? m.mark_price - m.prev_day_price : null;
});

// ---- Funding countdown: Phoenix settles funding every hour, on the hour. ----
const now = ref(Date.now());
let clock: number | undefined;
onMounted(() => (clock = window.setInterval(() => (now.value = Date.now()), 1000)));
onBeforeUnmount(() => window.clearInterval(clock));
const countdown = computed(() => {
  const left = 3_600_000 - (now.value % 3_600_000);
  const m = Math.floor(left / 60_000);
  const s = Math.floor((left % 60_000) / 1000);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
});

// ---- More perps (same asset class) and related prediction markets ----
const sideTab = ref<'more' | 'related'>('more');
// Order Book sits beside the chart (Polymarket / Phoenix / Lighter layout); the book icon hides it.
// Hidden by default like Polymarket (chart gets the full column); the choice is remembered.
const showBook = ref(false);
// About is held to the trades card's height (Read more opens the rest).
const aboutEl = ref<HTMLElement | null>(null);
const aboutBody = ref<HTMLElement | null>(null);
const aboutOpen = ref(false);
const aboutOverflows = ref(false);
let aboutRo: ResizeObserver | undefined;
let aboutRaf = 0;
// Shrink the text (15px down to 12px) until it fits the height the trades card sets.
const aboutFont = ref(15);
let fitting = false;
function measureAbout() {
  const el = aboutBody.value;
  if (!el || aboutOpen.value || fitting) return;
  fitting = true;
  let fs = 15;
  el.style.setProperty('--about-fs', `${fs}px`);
  while (el.scrollHeight > el.clientHeight + 1 && fs > 12) {
    fs -= 0.5;
    el.style.setProperty('--about-fs', `${fs}px`);
  }
  aboutFont.value = fs;
  aboutOverflows.value = el.scrollHeight > el.clientHeight + 1;
  fitting = false;
}
watch(() => market.value?.description, () => requestAnimationFrame(measureAbout));
watch(aboutBody, (el) => {
  aboutRo?.disconnect();
  cancelAnimationFrame(aboutRaf);
  if (!el || typeof ResizeObserver === 'undefined') return;
  aboutRo = new ResizeObserver(() => {
    cancelAnimationFrame(aboutRaf);
    aboutRaf = requestAnimationFrame(measureAbout);
  });
  aboutRo.observe(el);
});
onBeforeUnmount(() => {
  aboutRo?.disconnect();
  cancelAnimationFrame(aboutRaf);
});
onMounted(() => (showBook.value = localStorage.getItem('janus.perps.book') === '1'));
watch(showBook, (v) => localStorage.setItem('janus.perps.book', v ? '1' : '0'));
const morePerps = computed(() => {
  const m = market.value;
  if (!m) return [];
  return markets.value
    .filter((x) => x.symbol !== m.symbol && perpClass(x) === perpClass(m))
    .sort((a, b) => (b.volume_24h_usd ?? 0) - (a.volume_24h_usd ?? 0))
    .slice(0, 10);
});
const { sparks, want } = useSparks();
// Busy markets' sparklines arrive with the market list; any others come in one batched request.
watch(
  morePerps,
  (list) => {
    if (typeof window !== 'undefined') void want(list.map((m) => m.symbol));
  },
  { immediate: true },
);
const faqAll = ref(false);
const related = ref<any[]>([]);
const relatedLoading = ref(false);
async function loadRelated() {
  const m = market.value;
  if (!m) return;
  relatedLoading.value = true;
  try {
    const q = m.asset_class === 'crypto' || m.name.length > 14 ? m.name.split(' ')[0]! : m.name;
    const r = await api.searchPredictionEvents(q, 30);
    // Still-open markets only, biggest first (like Polymarket's row).
    const now = Date.now() / 1000;
    related.value = (r.events || [])
      .filter((ev: any) => !ev.close_time_unix || ev.close_time_unix > now)
      .filter((ev: any) => Number(ev.volume_micro_usd || 0) > 0)
      .filter((ev: any) => (ev.markets || []).some((m: any) => (m.status || 'open') !== 'closed'))
      .sort((a: any, b: any) => Number(b.volume_micro_usd || 0) - Number(a.volume_micro_usd || 0))
      .slice(0, 10);
  } catch {
    related.value = [];
  } finally {
    relatedLoading.value = false;
  }
}

// ---- Largest recent trades (Phoenix fills carry no trader address) ----
const fills = ref<{ side: 'long' | 'short'; size: number; notional_usd: number; price: number; time: string; signature: string }[]>([]);
const fillsLoading = ref(false);
async function loadFills() {
  const m = market.value;
  if (!m) return;
  fillsLoading.value = true;
  try {
    fills.value = (await api.getPhoenixFills(m.symbol, 200, 10)).fills;
  } catch {
    fills.value = [];
  } finally {
    fillsLoading.value = false;
  }
}
function ago(t: string) {
  const s = Math.max(0, Math.round((now.value - Date.parse(t)) / 1000));
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.round(s / 60)}m ago`;
  if (s < 86400) return `${Math.round(s / 3600)}h ago`;
  return `${Math.round(s / 86400)}d ago`;
}

watch(
  () => market.value?.symbol,
  (s) => {
    if (!s) return;
    void loadRelated();
    void loadFills();
  },
  { immediate: true },
);

async function copyLink() {
  try {
    await navigator.clipboard.writeText(window.location.href);
  } catch {
    /* clipboard blocked */
  }
}

const { activeSession, refreshVaultBalances } = useSessionKey();
const toast = useToast();
const trade = usePhoenixTrade();
const { demoMode, demoPhxPositions, demoPhxCrossUsd, openDemoPerp, closeDemoPerp, moveDemoPhoenixToShield } = useJudgeDemo();
const STEP_LABEL: Record<string, string> = {
  registering: 'Opening Your Phoenix Account…',
  depositing: 'Moving USDC to Phoenix…',
  building: 'Building Order…',
  signing: 'Signing…',
  sending: 'Sending…',
  confirming: 'Confirming…',
  withdrawing: 'Withdrawing to Shield…',
};
const tradeBusy = computed(() => STEP_LABEL[trade.step.value] ?? null);

const phxPositions = ref<PhoenixPosition[]>([]);
const phxCrossUsd = ref(0);
const phxRegistered = ref(false);
const phxLoading = ref(false);
const closeTarget = ref<PhoenixPosition | null>(null);
const closeBusy = ref(false);
const withdrawBusy = ref(false);

async function loadTrader() {
  if (!activeSession.value) {
    phxPositions.value = [];
    phxCrossUsd.value = 0;
    phxRegistered.value = false;
    return;
  }
  if (demoMode.value) {
    phxRegistered.value = true;
    phxCrossUsd.value = demoPhxCrossUsd.value;
    const mark = Number(market.value?.mark_price || 0);
    phxPositions.value = demoPhxPositions.value.map((p) => {
      const diff = p.side === 'long' ? mark - p.entry_price_usd : p.entry_price_usd - mark;
      const pnl = mark > 0 ? Number((diff * p.size_base).toFixed(2)) : 0;
      return { ...p, unrealized_pnl_usd: pnl };
    });
    return;
  }
  phxLoading.value = true;
  try {
    const res = await api.getPhoenixTrader(activeSession.value.pubkey);
    phxRegistered.value = !!res.registered;
    phxCrossUsd.value = Number(res.cross_collateral_usd || 0);
    phxPositions.value = res.positions || [];
  } catch {
    phxPositions.value = [];
  } finally {
    phxLoading.value = false;
  }
}

watch([() => activeSession.value?.pubkey, () => demoPhxPositions.value, () => demoPhxCrossUsd.value, () => market.value?.mark_price], loadTrader, { immediate: true });

async function confirmClose() {
  if (!activeSession.value || !closeTarget.value) return;
  closeBusy.value = true;
  const pos = closeTarget.value;
  try {
    if (demoMode.value) {
      const { sig } = closeDemoPerp(pos, Number(market.value?.mark_price || pos.entry_price_usd));
      toast.success(`Simulated Close: ${pos.symbol} ${pos.side.toUpperCase()}`, 'Settled to simulated Phoenix margin.', sig);
      closeTarget.value = null;
      await loadTrader();
      return;
    }
    const sig = await trade.closePosition(activeSession.value.keypair, pos);
    toast.success(`Closed ${pos.symbol} ${pos.side.toUpperCase()}`, 'Position settled back to Phoenix margin.', sig);
    closeTarget.value = null;
    await Promise.all([loadTrader(), refreshVaultBalances(api.getWalletBalances)]);
  } catch (e) {
    toast.error('Close Failed', e instanceof Error ? e.message : String(e));
  } finally {
    closeBusy.value = false;
  }
}

async function handlePhoenixWithdraw() {
  if (!activeSession.value || phxCrossUsd.value < 1) return;
  withdrawBusy.value = true;
  try {
    if (demoMode.value) {
      const { sig, netUsd } = moveDemoPhoenixToShield();
      toast.success(`Simulated Move: $${netUsd.toFixed(2)} USDC to Shield`, 'Instant unwrap (~0.19% Ember fee, $0 simulated).', sig);
      await loadTrader();
      return;
    }
    const amt = Math.floor(phxCrossUsd.value * 1_000_000) / 1_000_000;
    const sig = await trade.withdrawFromPhoenix(activeSession.value.keypair, amt);
    toast.success(`Moved $${amt.toFixed(2)} USDC to Shield`, 'Instant unwrap complete (~0.19% Ember fee).', sig);
    await Promise.all([loadTrader(), refreshVaultBalances(api.getWalletBalances)]);
  } catch (e) {
    toast.error('Withdraw Failed', e instanceof Error ? e.message : String(e));
  } finally {
    withdrawBusy.value = false;
  }
}

/** Register once (if needed), then the order with its collateral and TP/SL in one transaction. */
async function onSubmit(o: TicketOrder) {
  const shield = activeSession.value?.keypair;
  if (!shield) return emit('open-session');
  if (o.kind === 'limit' && o.tif === 'ioc') {
    toast.info('Use a Market Order to Fill Now', 'Phoenix limit orders rest in the book until filled or cancelled.');
    return;
  }
  try {
    if (demoMode.value) {
      const marginUsd = Math.floor(o.marginUsd * 1e6) / 1e6;
      const entry = Number(o.kind === 'limit' ? (o.limitPrice ?? market.value?.mark_price ?? 1) : (market.value?.mark_price || o.estEntry || 1));
      const sig = openDemoPerp({
        symbol: o.symbol,
        side: o.side,
        quantity: Number(o.sizeBase.toPrecision(6)),
        entryPrice: entry,
        marginUsd,
      });
      toast.success(`Simulated ${o.side === 'long' ? 'Long' : 'Short'} ${o.symbol} (Live Book)`, `Filled @ ${perpPrice(entry)} ($0 real funds).`, sig);
      await loadTrader();
      return;
    }
    const sig = await trade.placeOrder(shield, {
      symbol: o.symbol,
      side: o.side,
      kind: o.kind,
      quantity: Number(o.sizeBase.toPrecision(6)),
      price: o.kind === 'limit' ? o.limitPrice : o.estEntry,
      post_only: o.kind === 'limit' && o.tif === 'post',
      transfer_usd: Math.floor(o.marginUsd * 1e6) / 1e6,
      take_profit: o.takeProfit,
      stop_loss: o.stopLoss,
    });
    toast.success(`${o.side === 'long' ? 'Long' : 'Short'} ${o.symbol} Placed`, o.takeProfit || o.stopLoss ? 'Your TP / SL is live on-chain.' : undefined, sig);
    void Promise.all([loadTrader(), refreshVaultBalances(api.getWalletBalances)]);
  } catch (e) {
    toast.error('Order Not Placed', e instanceof Error ? e.message : String(e));
  }
}

const pct = (v: number | null | undefined, d = 4) => (v === null || v === undefined ? '—' : `${v >= 0 ? '' : '−'}${Math.abs(v).toFixed(d)}%`);
const classLabel = computed(() => (market.value ? PERP_CLASS_LABEL[perpClass(market.value)] : ''));
const longName = computed(() => (market.value ? `${market.value.name} (${market.value.symbol})` : ''));
const faqs = computed(() => {
  const m = market.value;
  if (!m) return [];
  return [
    { q: `What is ${m.symbol} on Janus?`, a: `A perpetual future that tracks ${m.name}. You go long if you think it rises or short if you think it falls, with no expiry date. It trades on Phoenix, placed from your Shield.` },
    { q: `What leverage is available for ${m.symbol}?`, a: `Up to ${Math.round(m.max_leverage)}x for smaller positions. Phoenix lowers the maximum as a position grows.` },
    { q: `How is the ${m.symbol} price set?`, a: `Trades happen on Phoenix's order book. The mark price (${perpPrice(m.mark_price)}) decides your profit, loss and liquidation; the oracle price (${perpPrice(m.oracle_price)}) is the outside reference that funding pulls it toward.` },
    { q: `Can I short ${m.symbol}?`, a: `Yes. Pick Short on the order slip: you gain if ${m.symbol} falls.` },
    { q: `What is the funding rate for ${m.symbol}?`, a: `Right now ${pct(m.funding_rate_hourly)} per hour (${pct(m.funding_rate_annual, 1)} a year). It is paid every hour, on the hour; ${(m.funding_rate_hourly ?? 0) >= 0 ? 'longs pay shorts' : 'shorts pay longs'} at the current rate.` },
    { q: 'Who can see my position?', a: 'The trade is on-chain like every Phoenix trade, but it belongs to your Shield, funded through the Privacy Cash pool. Nothing on-chain links it to your wallet.' },
  ];
});

useHead({
  title: () => (market.value ? `${perpPrice(market.value.mark_price)} · ${longName.value} Perps · Janus` : 'Perps · Janus'),
});
</script>

<template>
  <div class="perp-page">
  <div v-if="notFound" class="jn-card nf">
    <h1>Market Not Found</h1>
    <p class="nf-sub">There's no perps market called “{{ routeSymbol }}”.</p>
    <NuxtLink to="/perps" class="btn">Browse All Perps</NuxtLink>
  </div>

  <div v-if="!notFound" class="mp">
    <div class="mp-main">
      <!-- Polymarket layout: title + chart on the left, order book beside them from the top. -->
      <div class="top" :class="{ 'with-book': showBook }">
        <div class="top-left">
          <div class="crumb-row">
            <nav class="crumbs text-sm text-dim" aria-label="Breadcrumb">
              <NuxtLink to="/perps">Perps</NuxtLink> · <span>{{ market?.name || routeSymbol }}</span>
            </nav>
            <div class="crumb-tools">
              <button type="button" class="icon-btn" :class="{ on: showBook }" :aria-pressed="showBook" aria-label="Show Order Book" title="Order Book" @click="showBook = !showBook">
                <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4h6a4 4 0 0 1 4 4v13a3 3 0 0 0-3-3H2z" /><path d="M22 4h-6a4 4 0 0 0-4 4v13a3 3 0 0 1 3-3h7z" /></svg>
              </button>
              <button
                type="button"
                class="icon-btn star"
                :class="{ on: starred }"
                :aria-pressed="starred"
                :aria-label="starred ? 'Remove from favorites' : 'Add to favorites'"
                :title="starred ? 'Remove from favorites' : 'Add to favorites'"
                @click="toggleFavorite(routeSymbol)"
              >
                <MIcon name="star" :size="19" :fill="starred" />
              </button>
              <button type="button" class="icon-btn" aria-label="Copy link" title="Copy link" @click="copyLink"><MIcon name="content_copy" :size="17" /></button>
            </div>
          </div>

          <header class="hero">
            <PerpLogo v-if="market" :market="market" :size="44" :radius="12" />
            <UiSkeleton v-else width="44px" height="44px" radius="12px" />
            <div class="hero-copy">
              <h1>
                {{ market?.symbol || routeSymbol }}
                <span class="text-dim">{{ market?.name }}</span>
              </h1>
              <div class="hero-price mono">
                <strong>{{ perpPrice(market?.mark_price) }}</strong>
                <span v-if="market?.change_24h_pct !== null && market" :class="up ? 'up' : 'down'">
                  {{ up ? '▲' : '▼' }} {{ perpPrice(absChange !== null ? Math.abs(absChange) : null) }} ({{ Math.abs(market.change_24h_pct!).toFixed(2) }}%)
                </span>
              </div>
            </div>
            <div class="hero-side">
              <span class="venue">on <PhoenixLogo :height="13" /></span>
            </div>
          </header>

          <PhoenixChart v-if="market" :symbol="market.symbol" :live-mark-usd="market.mark_price" />
          <UiSkeleton v-else width="100%" height="390px" radius="12px" />
        </div>
        <PerpOrderBook v-if="showBook" :book="book" :symbol="market?.symbol || ''" :rows="9" />
      </div>

      <section v-if="activeSession && (phxPositions.length || phxCrossUsd > 0 || phxRegistered)" class="jn-card pos-card" aria-label="Your Phoenix Positions">
        <div class="pos-head">
          <h2 class="h2">Your Shield on Phoenix</h2>
          <div class="pos-tools">
            <span class="mono text-sm">Margin Balance: <strong>${{ phxCrossUsd.toFixed(2) }}</strong></span>
            <button v-if="phxCrossUsd >= 1" type="button" class="pos-btn" :disabled="withdrawBusy" @click="handlePhoenixWithdraw">
              {{ withdrawBusy ? 'Moving…' : 'Move to Shield' }}
            </button>
          </div>
        </div>
        <p v-if="!phxLoading && !phxPositions.length" class="text-sm text-dim" style="margin: 0">No open Phoenix positions right now.</p>
        <div v-else class="pos-table-wrap">
          <table class="pos-table mono">
            <thead>
              <tr>
                <th>Market</th>
                <th>Side</th>
                <th>Size</th>
                <th>Entry</th>
                <th>Mark</th>
                <th>P&amp;L</th>
                <th />
              </tr>
            </thead>
            <tbody>
              <tr v-for="p in phxPositions" :key="`${p.symbol}-${p.subaccount_index}`">
                <td><NuxtLink :to="perpPath(p.symbol)" class="sym-link">{{ p.symbol }}</NuxtLink></td>
                <td :class="p.side === 'long' ? 'up' : 'down'">{{ p.side.toUpperCase() }}</td>
                <td>{{ p.size_base }}</td>
                <td>{{ perpPrice(p.entry_price_usd) }}</td>
                <td>{{ perpPrice(p.mark_price_usd) }}</td>
                <td :class="(p.unrealized_pnl_usd ?? 0) >= 0 ? 'up' : 'down'">
                  {{ p.unrealized_pnl_usd !== null ? `${p.unrealized_pnl_usd >= 0 ? '+' : '−'}$${Math.abs(p.unrealized_pnl_usd).toFixed(2)}` : '—' }}
                </td>
                <td class="pos-act">
                  <button type="button" class="pos-close" @click="closeTarget = p">Close</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="ov" aria-label="Overview">
        <h2 class="h2">Overview</h2>
        <dl class="ov-grid">
          <div><dt>Mark</dt><dd class="mono">{{ perpPrice(market?.mark_price) }}</dd></div>
          <div><dt>Oracle</dt><dd class="mono">{{ perpPrice(market?.oracle_price) }}</dd></div>
          <div>
            <dt>24h Change</dt>
            <dd class="mono" :class="up ? 'up' : 'down'">{{ market?.change_24h_pct !== null && market ? `${up ? '+' : '−'}${Math.abs(market.change_24h_pct!).toFixed(2)}%` : '—' }}</dd>
          </div>
          <div><dt>24h Volume</dt><dd class="mono">{{ compactUsd(market?.volume_24h_usd) }}</dd></div>
          <div><dt>Open Interest</dt><dd class="mono">{{ compactUsd(market?.open_interest_usd) }}</dd></div>
          <div>
            <dt>Funding <span class="text-dim">/ Next In</span></dt>
            <dd class="mono"><span :class="(market?.funding_rate_hourly ?? 0) >= 0 ? 'up' : 'down'">{{ pct(market?.funding_rate_hourly) }}</span> <span class="text-dim">/ {{ countdown }}</span></dd>
          </div>
        </dl>
      </section>

      <section class="tabs-card">
        <div class="pm-tabs">
          <button type="button" :class="{ active: sideTab === 'more' }" @click="sideTab = 'more'">More Perps</button>
          <button type="button" :class="{ active: sideTab === 'related' }" @click="sideTab = 'related'">Related Markets</button>
        </div>
        <div v-if="sideTab === 'more'" class="rail">
          <PerpMarketCard v-for="m in morePerps" :key="m.symbol" :market="m" :closes="sparks[m.symbol] || []" />
        </div>
        <div v-else class="rail">
          <template v-if="relatedLoading"><UiSkeleton v-for="i in 4" :key="i" width="216px" height="132px" radius="18px" /></template>
          <RelatedMarketCard v-for="ev in related" :key="ev.event_id" :event="ev" />
          <p v-if="!relatedLoading && !related.length" class="text-dim text-sm empty">No prediction markets about {{ market?.name }} right now.</p>
        </div>
      </section>

      <div class="pair">
      <section class="jn-card trades" aria-labelledby="lt-h">
        <h2 id="lt-h" class="h2">Largest Recent {{ market?.symbol }} Trades</h2>
        <p class="text-xs text-dim sub">Every Phoenix trade is public. These come from the last 200 fills; a Janus trade looks the same, but its address leads nowhere.</p>
        <template v-if="fillsLoading && !fills.length"><UiSkeleton v-for="i in 5" :key="i" width="100%" height="36px" /></template>
        <div v-for="(f, i) in fills" :key="f.signature + i" class="fill">
          <span class="rank mono">{{ i + 1 }}</span>
          <span class="side" :class="f.side === 'long' ? 'up' : 'down'">{{ f.side === 'long' ? 'LONG' : 'SHORT' }}</span>
          <span class="mono">${{ f.notional_usd.toLocaleString('en-US', { maximumFractionDigits: 0 }) }}</span>
          <span class="mono text-dim">@ {{ perpPrice(f.price) }}</span>
          <span class="text-dim text-xs">{{ ago(f.time) }}</span>
          <a :href="`https://solscan.io/tx/${f.signature}`" target="_blank" rel="noopener noreferrer" class="tx" aria-label="View on Solscan"><MIcon name="open_in_new" :size="15" /></a>
        </div>
        <p v-if="!fillsLoading && !fills.length" class="text-dim text-sm empty">No recent trades.</p>
      </section>

      <section ref="aboutEl" class="jn-card about" :class="{ clamp: !aboutOpen, overflow: aboutOverflows }" aria-labelledby="ab-h">
        <h2 id="ab-h" class="h2">About {{ longName }} Perps</h2>
        <div ref="aboutBody" class="about-body">
        <p v-if="market?.description">{{ market.description }}</p>
        <h3>How {{ market?.symbol }} Perps Work</h3>
        <p>
          A perp follows the price of {{ market?.name }} with no expiry. Go long to gain if it rises, short to gain if it falls. An hourly
          funding payment between longs and shorts keeps the perp close to the real price.
        </p>
        <h3>Leverage, Margin and Liquidation</h3>
        <p>
          Leverage multiplies both gains and losses. Up to {{ Math.round(market?.max_leverage || 1) }}x is available. If the price moves far
          enough against you, the position closes and you lose the margin you put in, never more. The slip shows that price before you trade.
        </p>
        <h3>Trading {{ market?.symbol }} Privately on Janus</h3>
        <p>
          Janus places the trade on Phoenix from your Shield, a fresh address funded through the Privacy Cash pool. Same order book, same
          price as everyone else; the only difference is that nothing on-chain leads back to your wallet.
        </p>
        </div>
        <button v-if="aboutOverflows || aboutOpen" type="button" class="about-more" @click="aboutOpen = !aboutOpen">
          {{ aboutOpen ? 'Show less' : 'Read more' }}
        </button>
      </section>

      </div>

      <PredComments v-if="market" venue="phoenix" :event-id="market.symbol" @open-session="emit('open-session')" />

      <section class="jn-card faq" aria-labelledby="faq-h">
        <h2 id="faq-h" class="h2">FAQs</h2>
        <details v-for="f in faqAll ? faqs : faqs.slice(0, 5)" :key="f.q" class="faq-item">
          <summary>{{ f.q }} <MIcon name="expand_more" :size="18" class="chev" /></summary>
          <p>{{ f.a }}</p>
        </details>
        <button v-if="faqs.length > 5" type="button" class="view-more" @click="faqAll = !faqAll">
          {{ faqAll ? 'View less' : 'View more' }} <MIcon name="expand_more" :size="16" :style="{ transform: faqAll ? 'rotate(180deg)' : '' }" />
        </button>
      </section>
    </div>

    <aside class="mp-side">
      <PhoenixTicket v-if="market" :market="market" :book="book" :registered="phxRegistered" @open-connect="emit('open-connect')" @open-session="emit('open-session')" :busy="tradeBusy" @submit="onSubmit" />
      <UiSkeleton v-else width="100%" height="420px" radius="16px" />
    </aside>
  </div>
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
.perp-page {
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.mp {
  /* Polymarket geometry: main column, then a 388px sticky rail holding a 340px slip. */
  display: grid;
  grid-template-columns: minmax(0, 1fr) 388px;
  gap: 0;
  align-items: start;
}
.mp-main {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}
.mp-side {
  position: sticky;
  top: 72px;
  padding: 16px 16px 16px 32px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.top {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 32px;
  align-items: start;
  --chart-h: 330px;
}
.top.with-book {
  grid-template-columns: minmax(0, 1fr) 340px;
}
.top-left {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}
.crumb-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 34px;
}
.crumb-tools {
  display: flex;
  gap: 4px;
}
.chart-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 12px;
  align-items: start;
  /* chart canvas height; the book (tabs + 10 asks + spread + 10 bids) is about this tall */
  --chart-h: 500px;
}
.chart-row.with-book {
  grid-template-columns: minmax(0, 1fr) 300px;
}
.chart-row .ob {
  height: calc(var(--chart-h) + 40px);
}
.icon-btn.on {
  color: var(--jn-text);
  background: var(--jn-control-bg);
}
.crumbs a {
  color: inherit;
  text-decoration: none;
}
.crumbs a:hover {
  color: var(--jn-text);
}
.hero {
  display: flex;
  align-items: center;
  gap: 14px;
}
.hero-copy {
  flex: 1;
  min-width: 0;
}
.hero h1 {
  margin: 0;
  font-size: 1.4rem;
  font-weight: 800;
  display: flex;
  align-items: baseline;
  gap: 8px;
  flex-wrap: wrap;
}
.hero h1 .text-dim {
  font-size: 1rem;
  font-weight: 500;
}
.cls {
  font-size: 11px;
  font-weight: 700;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--jn-brand-tint);
  color: var(--jn-brand-text);
  align-self: center;
}
.hero-price {
  display: flex;
  align-items: baseline;
  gap: 10px;
  margin-top: 2px;
}
.hero-price strong {
  font-size: 1.6rem;
}
.hero-price span {
  font-weight: 600;
}
.hero-side {
  display: flex;
  align-items: center;
  gap: 12px;
  align-self: flex-start;
}
.rail {
  display: flex;
  gap: 12px;
  overflow-x: auto;
  scroll-snap-type: x mandatory;
  scrollbar-width: none;
  /* Room for the hover lift and glow, which a scrolling row would otherwise clip. */
  padding: 6px 24px 16px 0;
  margin: -6px 0 -14px;
  mask-image: linear-gradient(90deg, #000 calc(100% - 40px), transparent);
}
.rail::-webkit-scrollbar {
  display: none;
}
.rail > * {
  flex: 0 0 216px;
  scroll-snap-align: start;
}
.tabs-card {
  padding: 4px 0 0;
}
.view-more {
  margin-top: 6px;
  border: 0;
  background: transparent;
  color: var(--jn-text-muted);
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.view-more:hover {
  color: var(--jn-text);
}
.pair {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  align-items: stretch;
}
/* Size containment: About adds no height of its own, so the row is as tall as the trades card. */
.about {
  display: flex;
  flex-direction: column;
}
.about.clamp {
  contain: size;
}
.about.clamp .about-body {
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
.about-body {
  font-size: var(--about-fs, 15px);
}
/* Only if it still can't fit at the smallest size: fade the end above Read more. */
.about.clamp.overflow .about-body {
  mask-image: linear-gradient(#000 calc(100% - 40px), transparent);
}
.about-more {
  border: 0;
  background: none;
  padding: 0;
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  color: var(--jn-brand-text);
  cursor: pointer;
}
.about-more {
  align-self: flex-start;
  margin-top: 6px;
}
.venue {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--jn-text-xs);
  font-weight: 700;
  color: var(--jn-text-muted);
}
.icon-btn.star.on {
  color: #fbbf24;
}
.icon-btn {
  border: 0;
  background: transparent;
  color: var(--jn-text-subtle);
  padding: 7px;
  border-radius: var(--jn-r-tab);
  display: inline-flex;
  cursor: pointer;
}
.icon-btn:hover {
  color: var(--jn-text);
  background: var(--jn-hover-faint);
}
.h2 {
  margin: 0 0 12px;
  font-size: var(--jn-text-heading);
  font-weight: 700;
}
.trades,
.about,
.faq {
  padding: 18px 20px;
}
.ov {
  padding: 8px 0 0;
}
.ov .h2 {
  font-size: var(--jn-text-body);
  margin: 0;
  padding: 0 0 12px 14px;
  border-bottom: 1px solid var(--jn-divider);
}
.ov .ov-grid {
  padding: 14px 14px 0;
}
.ov-grid {
  display: grid;
  grid-template-columns: repeat(6, auto);
  justify-content: space-between;
  gap: 14px 18px;
  margin: 0;
}
.ov-grid dt {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
  margin-bottom: 4px;
}
.ov-grid dd {
  margin: 0;
  font-size: var(--jn-text-sm);
  white-space: nowrap;
}
.tabs-card .pm-tabs {
  margin-bottom: 8px;
}
.list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.rel {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 9px 10px;
  border-radius: 12px;
  color: inherit;
  text-decoration: none;
  font-size: var(--jn-text-sm);
}
.rel:hover {
  background: var(--jn-hover-faint);
}
.rel-img {
  width: 34px;
  height: 34px;
  border-radius: 9px;
  object-fit: cover;
}
.rel-title {
  flex: 1;
  min-width: 0;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.sub {
  margin: -6px 0 10px;
}
.fill {
  display: grid;
  grid-template-columns: 18px 44px minmax(0, 1fr) minmax(0, 1fr) 54px 18px;
  align-items: center;
  gap: 10px;
  padding: 8px 6px;
  border-bottom: 1px solid var(--jn-divider);
  font-size: var(--jn-text-sm);
}
.fill:last-of-type {
  border-bottom: 0;
}
.rank {
  color: var(--jn-text-subtle);
}
.side {
  font-size: 11px;
  font-weight: 800;
}
.tx {
  color: var(--jn-text-subtle);
  display: inline-flex;
}
.tx:hover {
  color: var(--jn-text);
}
.about p {
  margin: 0 0 0.8em;
  color: var(--jn-text-muted);
  line-height: 1.6;
  font-size: inherit;
}
.about h3 {
  margin: 1em 0 0.35em;
  font-size: inherit;
}
.faq-item {
  border-bottom: 1px solid var(--jn-divider);
}
.faq-item:last-child {
  border-bottom: 0;
}
.faq-item summary {
  list-style: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 13px 0;
  font-weight: 600;
  cursor: pointer;
}
.faq-item summary::-webkit-details-marker {
  display: none;
}
.faq-item[open] .chev {
  transform: rotate(180deg);
}
.chev {
  transition: transform 160ms ease;
  color: var(--jn-text-subtle);
}
.faq-item p {
  margin: 0 0 14px;
  color: var(--jn-text-muted);
  line-height: 1.6;
  font-size: var(--jn-text-sm);
}
.empty {
  padding: 10px;
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
.nf {
  padding: 40px;
  text-align: center;
}
.pos-card {
  padding: 16px 18px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.pos-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}
.pos-tools {
  display: flex;
  align-items: center;
  gap: 10px;
}
.pos-btn,
.pos-close {
  padding: 5px 11px;
  border-radius: 8px;
  font-size: 12px;
  font-weight: 600;
}
.pos-close {
  color: #f87171;
}
.pos-table-wrap {
  overflow-x: auto;
}
.pos-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
}
.pos-table th {
  text-align: left;
  padding: 6px 8px;
  color: var(--jn-text-subtle);
  font-weight: 500;
  border-bottom: 1px solid rgb(255 255 255 / 0.06);
}
.pos-table td {
  padding: 9px 8px;
  border-bottom: 1px solid rgb(255 255 255 / 0.04);
}
.sym-link {
  color: var(--jn-text);
  font-weight: 600;
  text-decoration: none;
}
.sym-link:hover {
  color: #c4b5fd;
}
.pos-act {
  text-align: right;
}
.nf .btn {
  display: inline-block;
  margin-top: 14px;
  padding: 10px 18px;
  border-radius: 999px;
  background: var(--jn-brand);
  color: #fff;
  text-decoration: none;
  font-weight: 600;
}
@media (max-width: 1100px) {
  .ov-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}
@media (max-width: 1200px) {
  .top.with-book {
    grid-template-columns: minmax(0, 1fr);
  }
  .chart-row.with-book {
    grid-template-columns: minmax(0, 1fr);
  }
  .chart-row .ob {
    height: auto;
  }
}
@media (max-width: 1100px) {
  .pair {
    grid-template-columns: 1fr;
  }
  /* Stacked: nothing to match, so cap About at a fixed height instead. */
  .about.clamp {
    contain: none;
    max-height: 420px;
  }
}
@media (max-width: 980px) {
  .mp {
    grid-template-columns: 1fr;
  }
  .mp-side {
    position: static;
    padding: 0;
  }
}
</style>
