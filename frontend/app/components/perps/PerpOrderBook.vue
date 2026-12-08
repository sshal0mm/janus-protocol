<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { type PhoenixBook } from '../../composables/usePhoenixPerps';

/**
 * Order book beside the chart, like Polymarket's: Price / Amount / Total, asks over a spread row
 * over bids, depth bars by running total. The Total header switches the unit (USD or the coin).
 */
const props = withDefaults(defineProps<{ book: PhoenixBook | null; symbol: string; rows?: number }>(), { rows: 9 });

const unit = ref<'usd' | 'coin'>('usd');
const unitMenu = ref(false);
function close() {
  unitMenu.value = false;
}
onMounted(() => document.addEventListener('click', close));
onBeforeUnmount(() => document.removeEventListener('click', close));

type Row = { p: number; amt: number; total: number };
function build(levels: [number, number][]): Row[] {
  let t = 0;
  return levels.slice(0, props.rows).map(([p, s]) => {
    t += unit.value === 'usd' ? p * s : s;
    return { p, amt: s, total: t };
  });
}
const askRows = computed(() => build(props.book?.asks || []).reverse());
const bidRows = computed(() => build(props.book?.bids || []));
const maxT = computed(() => Math.max(1e-9, askRows.value[0]?.total ?? 0, bidRows.value[bidRows.value.length - 1]?.total ?? 0));
const spread = computed(() => props.book?.spread ?? null);
const spreadPct = computed(() => (spread.value != null && props.book?.mid ? (spread.value / props.book.mid) * 100 : null));

const pxDigits = computed(() => {
  const m = props.book?.mid ?? 0;
  return m >= 1000 ? 0 : m >= 1 ? 2 : m >= 0.1 ? 4 : 6;
});
const fmtPx = (p: number) => p.toLocaleString('en-US', { minimumFractionDigits: pxDigits.value, maximumFractionDigits: pxDigits.value });
/** Amount column: always in the coin, like Polymarket (shown in thousandths for BTC-size coins). */
const fmtAmt = (s: number) => (s >= 1000 ? s.toLocaleString('en-US', { maximumFractionDigits: 0 }) : s >= 1 ? s.toFixed(2) : s.toPrecision(3));
const fmtTotal = (v: number) =>
  unit.value === 'usd' ? `$${v.toLocaleString('en-US', { maximumFractionDigits: 0 })}` : v >= 1 ? v.toFixed(2) : v.toPrecision(3);
</script>

<template>
  <section class="ob" aria-label="Order book">
    <div class="row head">
      <span>Price</span>
      <span>Amount</span>
      <span class="unit-wrap">
        <button type="button" class="unit-btn" :aria-expanded="unitMenu" @click.stop="unitMenu = !unitMenu">
          <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="m6 9 6 6 6-6" /></svg>
          Total ({{ unit === 'usd' ? 'USD' : symbol }})
        </button>
        <span v-if="unitMenu" class="unit-menu" role="menu">
          <button type="button" role="menuitemradio" :aria-checked="unit === 'usd'" :class="{ on: unit === 'usd' }" @click="unit = 'usd'">USD</button>
          <button type="button" role="menuitemradio" :aria-checked="unit === 'coin'" :class="{ on: unit === 'coin' }" @click="unit = 'coin'">{{ symbol }}</button>
        </span>
      </span>
    </div>
    <div v-if="!book" class="empty">Loading the book…</div>
    <template v-else>
      <div v-for="r in askRows" :key="`a${r.p}`" class="row lvl ask">
        <i class="bar" :style="{ width: `${(r.total / maxT) * 100}%` }" />
        <span class="mono">{{ fmtPx(r.p) }}</span><span class="mono">{{ fmtAmt(r.amt) }}</span><span class="mono">{{ fmtTotal(r.total) }}</span>
      </div>
      <div class="spread">
        <span>Spread</span>
        <span class="mono">${{ spread !== null ? fmtPx(spread) : '—' }}</span>
        <span class="mono">{{ spreadPct !== null ? `${spreadPct.toFixed(3)}%` : '' }}</span>
      </div>
      <div v-for="r in bidRows" :key="`b${r.p}`" class="row lvl bid">
        <i class="bar" :style="{ width: `${(r.total / maxT) * 100}%` }" />
        <span class="mono">{{ fmtPx(r.p) }}</span><span class="mono">{{ fmtAmt(r.amt) }}</span><span class="mono">{{ fmtTotal(r.total) }}</span>
      </div>
    </template>
  </section>
</template>

<style scoped>
.ob {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.row {
  position: relative;
  display: grid;
  grid-template-columns: 1fr 1fr 1.2fr;
  align-items: center;
  padding: 0 0 0 14px;
  font-size: var(--jn-text-sm);
}
.row > span {
  position: relative;
  text-align: right;
}
.row > span:first-of-type {
  text-align: left;
}
.head {
  height: 34px;
  color: var(--jn-text-muted);
  font-weight: 600;
}
.lvl {
  height: 25px;
  color: var(--jn-text);
}
.bar {
  position: absolute;
  left: 0;
  top: 1px;
  bottom: 1px;
  border-radius: 0 4px 4px 0;
}
.ask .bar {
  background: rgb(239 68 68 / 0.2);
}
.bid .bar {
  background: rgb(34 197 94 / 0.2);
}
.ask > span:first-of-type {
  color: #ef4444;
}
.bid > span:first-of-type {
  color: #22c55e;
}
.spread {
  display: flex;
  justify-content: center;
  gap: 16px;
  height: 25px;
  align-items: center;
  margin: 0;
  background: var(--jn-control-bg);
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
}
.unit-wrap {
  position: relative;
}
.unit-btn {
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  padding: 0;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.unit-btn:hover {
  color: var(--jn-text);
}
.unit-menu {
  position: absolute;
  right: 0;
  top: calc(100% + 6px);
  z-index: 10;
  display: flex;
  flex-direction: column;
  min-width: 96px;
  padding: 6px;
  border-radius: 12px;
  background: #17171c;
  border: 1px solid var(--jn-edge);
  box-shadow: 0 14px 30px -10px rgb(0 0 0 / 0.7);
}
.unit-menu button {
  border: 0;
  background: transparent;
  color: var(--jn-text);
  text-align: left;
  font: inherit;
  padding: 6px 10px;
  border-radius: 8px;
  cursor: pointer;
}
.unit-menu button:hover,
.unit-menu button.on {
  background: var(--jn-control-bg);
}
.empty {
  padding: 24px 14px;
  color: var(--jn-text-subtle);
  font-size: var(--jn-text-sm);
}
</style>
