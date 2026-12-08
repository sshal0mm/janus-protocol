<script setup lang="ts">
import { computed } from 'vue';

/**
 * Binary-market book. The venue reports resting BIDS for each side; a bid for NO at p¢
 * is an offer to sell YES at (100 - p)¢, so asks for one side are the other side's bids mirrored.
 */
const props = defineProps<{
  book: { yes_levels?: { price_cents: number; size: number }[]; no_levels?: { price_cents: number; size: number }[] } | null;
  side: 'yes' | 'no';
  depth?: number;
}>();

type Lvl = { price: number; size: number; total: number; pct: number };

function agg(levels: { price_cents: number; size: number }[] | undefined, mirror: boolean) {
  const m = new Map<number, number>();
  for (const l of levels || []) {
    if (!(l.price_cents > 0 && l.price_cents < 100) || l.size <= 0) continue;
    const p = mirror ? 100 - l.price_cents : l.price_cents;
    m.set(p, (m.get(p) ?? 0) + l.size);
  }
  return m;
}

const view = computed(() => {
  const depth = props.depth ?? 6;
  const own = props.side === 'yes' ? props.book?.yes_levels : props.book?.no_levels;
  const other = props.side === 'yes' ? props.book?.no_levels : props.book?.yes_levels;
  const bidsMap = agg(own, false);
  const asksMap = agg(other, true);

  // Best bids = highest prices; best asks = lowest prices.
  const bidsRaw = [...bidsMap.entries()].sort((a, b) => b[0] - a[0]).slice(0, depth);
  const asksRaw = [...asksMap.entries()].sort((a, b) => a[0] - b[0]).slice(0, depth);

  const withTotals = (rows: [number, number][]): Lvl[] => {
    let run = 0;
    return rows.map(([price, size]) => {
      run += (price * size) / 100;
      return { price, size, total: run, pct: 0 };
    });
  };
  const bids = withTotals(bidsRaw);
  const asks = withTotals(asksRaw);
  const maxTotal = Math.max(1, bids.at(-1)?.total ?? 0, asks.at(-1)?.total ?? 0);
  for (const r of [...bids, ...asks]) r.pct = Math.round((r.total / maxTotal) * 100);

  const bestBid = bids[0]?.price ?? null;
  const bestAsk = asks[0]?.price ?? null;
  return {
    bids,
    asks: asks.reverse(), // furthest ask on top, best ask sits right above the spread
    spread: bestBid !== null && bestAsk !== null ? Math.max(0, bestAsk - bestBid) : null,
    mid: bestBid !== null && bestAsk !== null ? (bestBid + bestAsk) / 2 : (bestBid ?? bestAsk),
  };
});

function usd(v: number) {
  return v >= 1000 ? `$${(v / 1000).toFixed(1)}K` : `$${v.toFixed(2)}`;
}
</script>

<template>
  <div class="book mono" role="table" :aria-label="`Order book, trade ${side}`">
    <div class="row head" role="row">
      <span class="c1" role="columnheader">Price</span>
      <span class="c2" role="columnheader">Shares</span>
      <span class="c3" role="columnheader">Total</span>
    </div>

    <div v-if="!view.asks.length && !view.bids.length" class="empty text-xs text-dim">
      No resting orders. Market orders fill through the Jupiter aggregator quote.
    </div>

    <template v-else>
      <div v-for="(r, i) in view.asks" :key="`a${i}`" class="row" role="row">
        <i class="bar ask" :style="{ width: `${r.pct}%` }" />
        <span class="c1 text-no">{{ r.price }}¢</span>
        <span class="c2">{{ r.size.toLocaleString() }}</span>
        <span class="c3 text-muted">{{ usd(r.total) }}</span>
      </div>
      <div class="row spread text-xs" role="row">
        <span class="c1">Mid {{ view.mid !== null ? `${view.mid.toFixed(1)}¢` : '—' }}</span>
        <span class="c2" />
        <span class="c3">Spread {{ view.spread !== null ? `${view.spread}¢` : '—' }}</span>
      </div>
      <div v-for="(r, i) in view.bids" :key="`b${i}`" class="row" role="row">
        <i class="bar bid" :style="{ width: `${r.pct}%` }" />
        <span class="c1 text-yes">{{ r.price }}¢</span>
        <span class="c2">{{ r.size.toLocaleString() }}</span>
        <span class="c3 text-muted">{{ usd(r.total) }}</span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.book {
  display: flex;
  flex-direction: column;
  font-size: var(--jn-text-xs);
}
.row {
  position: relative;
  display: grid;
  grid-template-columns: 1fr 1fr 1fr;
  padding: 5px 10px;
  font-variant-numeric: tabular-nums;
}
.row > span {
  position: relative;
  z-index: 1;
}
.c2 {
  text-align: center;
}
.c3 {
  text-align: right;
}
.row.head {
  color: var(--jn-text-subtle);
  font-family: var(--jn-font-sans);
  padding-bottom: 8px;
}
.bar {
  position: absolute;
  top: 1px;
  bottom: 1px;
  left: 0;
  border-radius: 3px;
  pointer-events: none;
}
.bar.ask {
  background: var(--pm-no-tint);
}
.bar.bid {
  background: var(--pm-yes-tint);
}
.spread {
  color: var(--jn-text-subtle);
  border-top: 1px solid var(--jn-divider);
  border-bottom: 1px solid var(--jn-divider);
  margin: 4px 0;
  font-family: var(--jn-font-sans);
}
.empty {
  padding: 18px 10px;
  font-family: var(--jn-font-sans);
}
</style>
