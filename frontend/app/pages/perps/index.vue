<script setup lang="ts">
import MIcon from '../../components/ui/MIcon.vue';
import { computed, defineAsyncComponent, ref, watch } from 'vue';

const PerpsExplainer = defineAsyncComponent(() => import('../../components/perps/PerpsExplainer.vue'));
import PerpMarketCard from '../../components/perps/PerpMarketCard.vue';
import PerpRow from '../../components/perps/PerpRow.vue';
import PerpLogo from '../../components/perps/PerpLogo.vue';
import UiSkeleton from '../../components/ui/UiSkeleton.vue';
import {
  PERP_CLASS_LABEL,
  compactUsd,
  perpClass,
  perpPath,
  perpPrice,
  usePhoenixPerps,
  useSparks,
  type PerpClass,
  type PhoenixMarket,
} from '../../composables/usePhoenixPerps';

/**
 * Perps Discover: Featured, Top gainers / losers, upcoming earnings, every market, and a short
 * About + FAQ. Data: Phoenix Perpetuals through janus-api.
 */
const { markets, loaded, loadError, reload } = usePhoenixPerps();
const { sparks, want } = useSparks();

type Tab = 'discover' | 'all' | PerpClass;
const emit = defineEmits<{ (e: 'open-connect'): void }>();
const explainOpen = ref(false);
const explainEverOpen = ref(false);
watch(explainOpen, (v) => v && (explainEverOpen.value = true));
const tab = ref<Tab>('discover');
const query = ref('');
const sortKey = ref<'volume' | 'change' | 'oi' | 'price'>('volume');

const byVolume = computed(() => [...markets.value].sort((a, b) => (b.volume_24h_usd ?? 0) - (a.volume_24h_usd ?? 0)));
const withChange = computed(() => markets.value.filter((m) => m.change_24h_pct !== null && (m.volume_24h_usd ?? 0) > 5_000));

const featured = computed(() => {
  const f = byVolume.value.filter((m) => m.classifications?.includes('featured'));
  return (f.length >= 5 ? f : byVolume.value).slice(0, 5);
});
const gainers = computed(() => [...withChange.value].sort((a, b) => b.change_24h_pct! - a.change_24h_pct!).filter((m) => m.change_24h_pct! > 0).slice(0, 4));
const losers = computed(() => [...withChange.value].sort((a, b) => a.change_24h_pct! - b.change_24h_pct!).filter((m) => m.change_24h_pct! < 0).slice(0, 4));
const earnings = computed(() => {
  const today = new Date().toISOString().slice(0, 10);
  return markets.value
    .filter((m) => m.next_earnings && m.next_earnings >= today)
    .sort((a, b) => a.next_earnings!.localeCompare(b.next_earnings!))
    .slice(0, 4);
});
const maxLev = computed(() => Math.round(Math.max(0, ...markets.value.map((m) => m.max_leverage))));
const counts = computed(() => {
  const c: Record<PerpClass, number> = { crypto: 0, stocks: 0, commodities: 0, fx: 0 };
  for (const m of markets.value) c[perpClass(m)]++;
  return c;
});

const table = computed(() => {
  const q = query.value.trim().toLowerCase();
  let list = markets.value.filter((m) => tab.value === 'all' || tab.value === 'discover' || perpClass(m) === tab.value);
  if (q) list = list.filter((m) => m.symbol.toLowerCase().includes(q) || m.name.toLowerCase().includes(q));
  const key: Record<typeof sortKey.value, (m: PhoenixMarket) => number> = {
    volume: (m) => m.volume_24h_usd ?? 0,
    change: (m) => m.change_24h_pct ?? -1e9,
    oi: (m) => m.open_interest_usd ?? 0,
    price: (m) => m.mark_price ?? 0,
  };
  return [...list].sort((a, b) => key[sortKey.value](b) - key[sortKey.value](a));
});
const tableShown = computed(() => (tab.value === 'discover' && !query.value ? table.value.slice(0, 10) : table.value));

watch(
  [featured, gainers, losers],
  () => want([...featured.value, ...gainers.value, ...losers.value].map((m) => m.symbol)),
  { immediate: true },
);

function viewAll(sort: typeof sortKey.value) {
  sortKey.value = sort;
  tab.value = 'all';
  if (typeof window !== 'undefined') document.getElementById('all-markets')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
}
function fmtFunding(v: number | null) {
  if (v === null || v === undefined) return '—';
  return `${v >= 0 ? '' : '−'}${Math.abs(v).toFixed(4)}%`;
}
function fmtDate(d: string) {
  try {
    return new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric' }).format(new Date(`${d}T12:00:00Z`));
  } catch {
    return d;
  }
}

const faqs = computed(() => [
  {
    q: 'What are perps?',
    a: 'Perpetual futures let you bet on a price going up (long) or down (short), with leverage and no expiry date. You keep the position open as long as your margin holds.',
  },
  {
    q: 'Who can see my trades?',
    a: 'The trade is public on Solana, like every Phoenix trade. But it comes from your Shield, a fresh address funded through the Privacy Cash pool, so nothing on-chain links it to your wallet.',
  },
  {
    q: 'What can I trade?',
    a: `${markets.value.length || 115} markets on Phoenix: ${counts.value.crypto} crypto, ${counts.value.stocks} stocks and ETFs, ${counts.value.commodities} commodities and ${counts.value.fx} FX pairs, up to ${maxLev.value || 100}x leverage depending on the market.`,
  },
  {
    q: 'What does it cost?',
    a: 'Phoenix charges 0.035% when your order takes a price and 0.005% when it waits in the book. Opening your Phoenix account costs a small one-time SOL deposit. Every cost is shown on the order slip before you confirm.',
  },
  {
    q: 'What is funding?',
    a: 'An hourly payment between longs and shorts that keeps the perp price close to the real price. When the perp trades above it, longs pay shorts; below it, shorts pay longs.',
  },
  {
    q: 'Can I lose more than I put in?',
    a: 'No. If the price moves against you far enough, the position is closed (liquidated) and you lose the margin in it, not more. The slip shows your liquidation price before you trade.',
  },
]);

useHead({ title: 'Perps · Trade stocks, crypto and commodities privately · Janus' });
</script>

<template>
  <div class="disc">
    <header class="disc-head">
      <div>
        <h1>Perps</h1>
        <p class="text-muted">
          Go long or short on {{ markets.length || 115 }} markets, from Bitcoin to Nvidia to gold, with up to {{ maxLev || 100 }}x. Every trade
          comes from your Shield, never your wallet.
        </p>
      </div>
      <button type="button" class="what-btn" @click="explainOpen = true"><MIcon name="help" :size="19" /> What Are Perps?</button>
    </header>

    <nav class="pm-tabs disc-tabs" aria-label="Perps categories">
      <button type="button" :class="{ active: tab === 'discover' }" @click="tab = 'discover'">Discover</button>
      <span class="pm-tab-sep" />
      <button type="button" :class="{ active: tab === 'all' }" @click="tab = 'all'">All Assets</button>
      <button v-for="c in (['crypto', 'stocks', 'commodities', 'fx'] as PerpClass[])" :key="c" type="button" :class="{ active: tab === c }" @click="tab = c">
        {{ PERP_CLASS_LABEL[c] }}
      </button>
    </nav>

    <div v-if="loadError && !markets.length" class="jn-card err">
      <span>Phoenix markets are unavailable right now.</span>
      <button type="button" class="more-btn" @click="reload()">Try Again</button>
    </div>

    <template v-if="tab === 'discover'">
      <section aria-labelledby="featured-h">
        <h2 id="featured-h" class="sec-h">Featured</h2>
        <div class="featured">
          <template v-if="!loaded">
            <UiSkeleton v-for="i in 5" :key="i" width="100%" height="176px" radius="18px" />
          </template>
          <PerpMarketCard v-for="m in featured" v-else :key="m.symbol" :market="m" :closes="sparks[m.symbol] || []" />
        </div>
      </section>

      <div class="movers">
        <section class="jn-card mover-card" aria-labelledby="gain-h">
          <div class="sec-row">
            <h2 id="gain-h" class="sec-h">Top Gainers</h2>
            <button type="button" class="view-all" @click="viewAll('change')">View All</button>
          </div>
          <template v-if="!loaded"><UiSkeleton v-for="i in 4" :key="i" width="100%" height="48px" /></template>
          <PerpRow v-for="m in gainers" :key="m.symbol" :market="m" :closes="sparks[m.symbol] || []" />
          <p v-if="loaded && !gainers.length" class="text-dim text-sm">Nothing is up today.</p>
        </section>
        <section class="jn-card mover-card" aria-labelledby="lose-h">
          <div class="sec-row">
            <h2 id="lose-h" class="sec-h">Top Losers</h2>
            <button type="button" class="view-all" @click="viewAll('change')">View All</button>
          </div>
          <template v-if="!loaded"><UiSkeleton v-for="i in 4" :key="i" width="100%" height="48px" /></template>
          <PerpRow v-for="m in losers" :key="m.symbol" :market="m" :closes="sparks[m.symbol] || []" />
          <p v-if="loaded && !losers.length" class="text-dim text-sm">Nothing is down today.</p>
        </section>
      </div>

      <section v-if="earnings.length" aria-labelledby="earn-h">
        <h2 id="earn-h" class="sec-h">Upcoming Earnings</h2>
        <div class="earn-grid">
          <NuxtLink v-for="m in earnings" :key="m.symbol" :to="perpPath(m.symbol)" class="earn">
            <PerpLogo :market="m" :size="36" />
            <div class="earn-copy">
              <strong>{{ m.symbol }} <span class="text-dim">{{ m.name }}</span></strong>
              <span class="mono">
                {{ perpPrice(m.mark_price) }}
                <span v-if="m.change_24h_pct !== null" :class="m.change_24h_pct >= 0 ? 'up' : 'down'">
                  {{ m.change_24h_pct >= 0 ? '↑' : '↓' }} {{ Math.abs(m.change_24h_pct).toFixed(2) }}%
                </span>
              </span>
            </div>
            <span class="earn-date">
              <span><MIcon name="event" :size="14" /> {{ fmtDate(m.next_earnings!) }}</span>
              <small v-if="m.next_earnings_time">{{ m.next_earnings_time === 'bmo' ? 'Before open' : m.next_earnings_time === 'amc' ? 'After close' : '' }}</small>
            </span>
          </NuxtLink>
        </div>
      </section>
    </template>

    <section id="all-markets" class="jn-card all" aria-labelledby="all-h">
      <div class="sec-row">
        <h2 id="all-h" class="sec-h">{{ tab === 'discover' ? 'Most Traded' : tab === 'all' ? 'All Markets' : PERP_CLASS_LABEL[tab] }}</h2>
        <label class="search">
          <MIcon name="search" :size="16" />
          <input v-model="query" type="search" placeholder="Search 115 markets" aria-label="Search perps markets" />
        </label>
      </div>
      <div class="tbl" role="table" aria-label="Perps markets">
        <div class="tr th" role="row">
          <span role="columnheader">Market</span>
          <button type="button" role="columnheader" :class="{ on: sortKey === 'price' }" @click="sortKey = 'price'">Price</button>
          <button type="button" role="columnheader" :class="{ on: sortKey === 'change' }" @click="sortKey = 'change'">24h</button>
          <button type="button" role="columnheader" class="hide-sm" :class="{ on: sortKey === 'volume' }" @click="sortKey = 'volume'">Volume</button>
          <button type="button" role="columnheader" class="hide-sm" :class="{ on: sortKey === 'oi' }" @click="sortKey = 'oi'">Open Interest</button>
          <span role="columnheader" class="hide-sm">Funding 1H</span>
          <span role="columnheader">Max</span>
        </div>
        <template v-if="!loaded"><UiSkeleton v-for="i in 6" :key="i" width="100%" height="44px" /></template>
        <NuxtLink v-for="m in tableShown" :key="m.symbol" :to="perpPath(m.symbol)" class="tr" role="row">
          <span class="t-mkt" role="cell">
            <PerpLogo :market="m" :size="28" :radius="8" />
            <span><strong>{{ m.symbol }}</strong> <span class="text-dim">{{ m.name }}</span></span>
          </span>
          <span class="mono" role="cell">{{ perpPrice(m.mark_price) }}</span>
          <span class="mono" role="cell" :class="(m.change_24h_pct ?? 0) >= 0 ? 'up' : 'down'">
            <template v-if="m.change_24h_pct !== null">{{ m.change_24h_pct >= 0 ? '↑' : '↓' }} {{ Math.abs(m.change_24h_pct).toFixed(2) }}%</template>
            <template v-else>—</template>
          </span>
          <span class="mono hide-sm" role="cell">{{ compactUsd(m.volume_24h_usd) }}</span>
          <span class="mono hide-sm" role="cell">{{ compactUsd(m.open_interest_usd) }}</span>
          <span class="mono hide-sm" role="cell" :class="(m.funding_rate_hourly ?? 0) >= 0 ? 'up' : 'down'">{{ fmtFunding(m.funding_rate_hourly) }}</span>
          <span class="mono lev" role="cell">{{ Math.round(m.max_leverage) }}x</span>
        </NuxtLink>
        <p v-if="loaded && !tableShown.length" class="text-dim text-sm empty">No market matches “{{ query }}”.</p>
      </div>
      <button v-if="tab === 'discover' && !query" type="button" class="more-btn" @click="viewAll('volume')">Show All {{ markets.length }} Markets</button>
    </section>

    <PerpsExplainer v-if="explainEverOpen" :open="explainOpen" :max-leverage="maxLev" @close="explainOpen = false" @start="explainOpen = false; emit('open-connect')" />

    <div id="perps-faq" class="about-faq">
      <section class="jn-card about" aria-labelledby="about-h">
        <h2 id="about-h" class="sec-h">About Perps on Janus</h2>
        <p>
          Perpetual futures let you go long or short on a price, with leverage and no expiry. A funding payment every hour keeps each
          contract close to the real price, and a position stays open as long as your margin holds.
        </p>
        <p>
          Janus trades on <strong>Phoenix</strong>, an order-book exchange on Solana: {{ markets.length || 115 }} markets across crypto,
          stocks like Nvidia and Tesla, gold, oil and currencies. You get Phoenix's prices and liquidity, but every trade is placed from
          your Shield, so your wallet never appears next to it.
        </p>
      </section>
      <section class="jn-card faq" aria-labelledby="faq-h">
        <h2 id="faq-h" class="sec-h">FAQs</h2>
        <details v-for="f in faqs" :key="f.q" class="faq-item">
          <summary>{{ f.q }} <MIcon name="expand_more" :size="18" class="chev" /></summary>
          <p>{{ f.a }}</p>
        </details>
      </section>
    </div>
  </div>
</template>

<style scoped>
.disc {
  display: flex;
  flex-direction: column;
  gap: 26px;
}
.disc-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
}
.disc-head h1 {
  margin: 0 0 4px;
  font-size: 2rem;
  font-weight: 800;
}
.disc-head p {
  margin: 0;
}
.what-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 11px 20px;
  border: 0;
  cursor: pointer;
  font-family: inherit;
  border-radius: var(--jn-r-pill);
  background: var(--jn-control-bg);
  color: var(--jn-text);
  font-size: var(--jn-text-body);
  font-weight: 600;
  text-decoration: none;
  white-space: nowrap;
}
.what-btn:hover {
  background: var(--jn-control-bg-hover);
}
.disc-tabs {
  margin-top: -8px;
}
.sec-h {
  margin: 0 0 12px;
  font-size: 1.1rem;
  font-weight: 700;
}
.sec-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 6px;
}
.sec-row .sec-h {
  margin: 0;
}
.featured {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  gap: 14px;
}
.movers {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 18px;
}
.mover-card {
  padding: 16px 12px 10px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.mover-card .sec-row {
  padding: 0 6px 6px;
}
.view-all {
  border: 0;
  border-radius: var(--jn-r-pill);
  padding: 6px 12px;
  background: var(--jn-brand);
  color: #fff;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  cursor: pointer;
}
.view-all:hover {
  background: var(--jn-brand-hover);
}
.earn-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
}
.earn {
  transition: transform 160ms ease, box-shadow 160ms ease, background 160ms ease;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px;
  border-radius: 16px;
  background: var(--jn-surface);
  color: inherit;
  text-decoration: none;
}
.earn:hover {
  background: var(--jn-surface-hover);
  box-shadow:
    inset 0 0 0 1px var(--jn-edge-strong),
    0 12px 32px -12px rgb(124 58 237 / 0.55);
  transform: translateY(-2px);
}
.earn-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  font-size: var(--jn-text-sm);
}
.earn-copy strong {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.earn-date small {
  font-weight: 600;
  color: var(--jn-text-subtle);
}
.earn-date > span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.earn-date {
  margin-left: auto;
  display: inline-flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 4px;
  font-size: var(--jn-text-xs);
  font-weight: 700;
  color: #a78bfa;
  white-space: nowrap;
}
.all {
  padding: 18px;
}
.search {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  border-radius: var(--jn-r-pill);
  background: var(--jn-control-bg);
  color: var(--jn-text-subtle);
  width: min(280px, 50%);
}
.search input {
  border: 0;
  background: transparent;
  padding: 8px 0;
  width: 100%;
  font-size: var(--jn-text-sm);
  color: var(--jn-text);
}
.tbl {
  display: flex;
  flex-direction: column;
  margin-top: 8px;
}
.tr {
  display: grid;
  grid-template-columns: minmax(0, 2.2fr) 1fr 0.9fr 1fr 1fr 0.9fr 56px;
  align-items: center;
  gap: 10px;
  padding: 10px 8px;
  border-radius: 10px;
  color: inherit;
  text-decoration: none;
  font-size: var(--jn-text-sm);
}
a.tr:hover {
  background: var(--jn-hover-faint);
}
.th {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
  border-bottom: 1px solid var(--jn-divider);
  border-radius: 0;
}
.th button {
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  font: inherit;
  padding: 0;
  cursor: pointer;
}
.th button.on {
  color: var(--jn-text);
  font-weight: 700;
}
.t-mkt {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.t-mkt > span {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.lev {
  font-weight: 700;
  color: var(--jn-text-muted);
}
.empty {
  padding: 14px 8px;
}
.more-btn {
  margin: 12px auto 0;
  display: block;
  border: 0;
  border-radius: var(--jn-r-pill);
  padding: 10px 20px;
  background: var(--jn-brand);
  color: #fff;
  font-weight: 600;
  cursor: pointer;
}
.more-btn:hover {
  background: var(--jn-brand-hover);
}
.err {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 14px 18px;
}
.err .more-btn {
  margin: 0;
}
.about-faq {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 18px;
  align-items: stretch; /* both cards always the same height */
  scroll-margin-top: 90px;
}
.about,
.faq {
  padding: 20px 22px;
}
.about p {
  margin: 0 0 12px;
  color: var(--jn-text-muted);
  line-height: 1.6;
  font-size: var(--jn-text-body);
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
  padding: 7px 0;
  font-size: var(--jn-text-sm);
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
  margin: 0 0 10px;
  color: var(--jn-text-muted);
  line-height: 1.6;
  font-size: var(--jn-text-sm);
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
@media (max-width: 1200px) {
  .featured {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .earn-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@media (max-width: 860px) {
  .movers,
  .about-faq {
    grid-template-columns: 1fr;
  }
  .featured {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .tr {
    grid-template-columns: minmax(0, 2fr) 1fr 0.9fr 48px;
  }
  .hide-sm {
    display: none;
  }
}
</style>
