<script setup lang="ts">
import { ColorType, LineStyle, createChart, type IChartApi, type ISeriesApi } from 'lightweight-charts';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../../composables/useJanusApi';

/**
 * Perps chart laid out like Polymarket's: O/H/L/C/V above the plot, a flat chart, and the
 * controls underneath — ranges on the left, the bar size (candles only) and line / candles on
 * the right. Line: Live · 1H · 1D · 1W · 1M · 3M · 1Y · All. Candles: 1D … All with 1m–1d bars.
 * Data: Phoenix candles via janus-api; the last bar follows the live mark price.
 */
const props = defineProps<{ symbol: string; liveMarkUsd: number | null }>();
const api = useJanusApi();

type Interval = '1m' | '5m' | '15m' | '1h' | '4h' | '1d';
const INTERVAL_SECS: Record<Interval, number> = { '1m': 60, '5m': 300, '15m': 900, '1h': 3600, '4h': 14_400, '1d': 86_400 };
const INTERVALS = Object.keys(INTERVAL_SECS) as Interval[];

type LineRange = 'Live' | '1H' | '1D' | '1W' | '1M' | '3M' | '1Y' | 'All';
type CandleRange = Exclude<LineRange, 'Live' | '1H'>;
const RANGE_SECS: Record<LineRange, number> = {
  Live: 30 * 60,
  '1H': 3600,
  '1D': 86_400,
  '1W': 604_800,
  '1M': 2_592_000,
  '3M': 7_776_000,
  '1Y': 31_536_000,
  All: Infinity,
};
/** Line mode picks the bar size itself. */
const LINE_INTERVAL: Record<LineRange, Interval> = {
  Live: '1m',
  '1H': '1m',
  '1D': '15m',
  '1W': '1h',
  '1M': '4h',
  '3M': '1d',
  '1Y': '1d',
  All: '1d',
};
const LINE_RANGES: LineRange[] = ['Live', '1H', '1D', '1W', '1M', '3M', '1Y', 'All'];
const CANDLE_RANGES: CandleRange[] = ['1D', '1W', '1M', '3M', '1Y', 'All'];
const MAX_BARS = 500;

const type = ref<'line' | 'candles'>('line');
const lineRange = ref<LineRange>('Live');
const candleRange = ref<CandleRange>('1D');
const candleInterval = ref<Interval>('15m');
const intervalMenu = ref(false);

/** Bar sizes that can show the chosen range in at most 500 bars (and aren't longer than it). */
const allowedIntervals = computed(() =>
  INTERVALS.filter((i) => {
    const r = RANGE_SECS[candleRange.value];
    if (r === Infinity) return INTERVAL_SECS[i] >= 3600;
    return r / INTERVAL_SECS[i] <= MAX_BARS && INTERVAL_SECS[i] < r;
  }),
);
watch(allowedIntervals, (list) => {
  if (!list.includes(candleInterval.value)) candleInterval.value = list[Math.min(1, list.length - 1)] ?? '1d';
});

const req = computed(() => {
  const interval = type.value === 'line' ? LINE_INTERVAL[lineRange.value] : candleInterval.value;
  const range = RANGE_SECS[type.value === 'line' ? lineRange.value : candleRange.value];
  const limit = range === Infinity ? MAX_BARS : Math.min(MAX_BARS, Math.max(2, Math.ceil(range / INTERVAL_SECS[interval])));
  return { interval, limit };
});

// ---- chart ----
interface Bar {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}
const el = ref<HTMLElement | null>(null);
let chart: IChartApi | null = null;
let candles: ISeriesApi<'Candlestick'> | null = null;
let line: ISeriesApi<'Area'> | null = null;
let vols: ISeriesApi<'Histogram'> | null = null;
const bars = ref<Bar[]>([]);
const hover = ref<Bar | null>(null);
const loading = ref(false);
const error = ref<string | null>(null);
let seq = 0;

function precision(p: number) {
  if (!Number.isFinite(p) || p <= 0) return 2;
  if (p >= 1000) return 0;
  if (p >= 1) return 2;
  if (p >= 0.1) return 4;
  if (p >= 0.001) return 5;
  return 7;
}
const prec = ref(2);
const fmt = (v: number) => v.toLocaleString('en-US', { minimumFractionDigits: prec.value, maximumFractionDigits: prec.value });
const fmtVol = (v: number) => (v >= 1e6 ? `${(v / 1e6).toFixed(2)}M` : v >= 1e3 ? `${(v / 1e3).toFixed(2)}K` : v.toFixed(2));
const legend = computed(() => hover.value ?? bars.value[bars.value.length - 1] ?? null);
const legendUp = computed(() => (legend.value ? legend.value.close >= legend.value.open : true));

const UP = '#22c55e';
const DOWN = '#ef4444';

function paint() {
  if (!candles || !line || !vols) return;
  const isLine = type.value === 'line';
  candles.applyOptions({ visible: !isLine });
  vols.applyOptions({ visible: !isLine });
  line.applyOptions({ visible: isLine });
  const list = bars.value;
  const up = list.length ? list[list.length - 1]!.close >= list[0]!.open : true;
  line.applyOptions({
    lineColor: up ? UP : DOWN,
    topColor: up ? 'rgba(34,197,94,0.18)' : 'rgba(239,68,68,0.18)',
    bottomColor: 'rgba(0,0,0,0)',
    priceLineColor: up ? UP : DOWN,
  });
  candles.applyOptions({ priceLineColor: list.length && list[list.length - 1]!.close >= list[list.length - 1]!.open ? UP : DOWN });
  const fmtOpts = { type: 'price' as const, precision: prec.value, minMove: 1 / 10 ** prec.value };
  candles.applyOptions({ priceFormat: fmtOpts });
  line.applyOptions({ priceFormat: fmtOpts });
  candles.setData(list as any);
  line.setData(list.map((b) => ({ time: b.time as any, value: b.close })));
  vols.setData(list.map((b) => ({ time: b.time as any, value: b.volume, color: b.close >= b.open ? 'rgba(34,197,94,0.35)' : 'rgba(239,68,68,0.35)' })));
  chart?.timeScale().applyOptions({ secondsVisible: req.value.interval === '1m' && type.value === 'line' && lineRange.value === 'Live' });
  chart?.timeScale().fitContent();
}

async function load() {
  const s = ++seq;
  loading.value = true;
  error.value = null;
  try {
    const { interval, limit } = req.value;
    const r = await api.getPhoenixCandles(props.symbol, interval, limit);
    if (s !== seq) return;
    const seen = new Set<number>();
    const list: Bar[] = [];
    for (const c of [...(r.candles || [])].sort((a: any, b: any) => a.time - b.time)) {
      if (seen.has(c.time)) continue;
      seen.add(c.time);
      list.push({ time: c.time, open: c.open, high: c.high, low: c.low, close: c.close, volume: c.volume || 0 });
    }
    prec.value = precision(list[list.length - 1]?.close ?? 0);
    bars.value = list;
    hover.value = null;
    paint();
    if (!list.length) error.value = 'No price history for this range yet.';
  } catch (e) {
    if (s === seq) error.value = 'Chart unavailable right now.';
  } finally {
    if (s === seq) loading.value = false;
  }
}

onMounted(() => {
  if (!el.value) return;
  chart = createChart(el.value, {
    autoSize: true,
    layout: { background: { type: ColorType.Solid, color: 'transparent' }, textColor: '#a1a1aa', fontFamily: 'inherit', fontSize: 12 },
    grid: { vertLines: { visible: false }, horzLines: { visible: false } },
    rightPriceScale: { borderVisible: false, scaleMargins: { top: 0.08, bottom: 0.16 } },
    timeScale: { borderVisible: false, timeVisible: true },
    crosshair: { vertLine: { color: 'rgba(255,255,255,0.2)' }, horzLine: { color: 'rgba(255,255,255,0.2)' } },
    handleScale: { axisPressedMouseMove: true },
    localization: { priceFormatter: (v: number) => fmt(v) },
  });
  vols = chart.addHistogramSeries({ priceFormat: { type: 'volume' }, priceScaleId: '', lastValueVisible: false, priceLineVisible: false });
  vols.priceScale().applyOptions({ scaleMargins: { top: 0.86, bottom: 0 } });
  candles = chart.addCandlestickSeries({
    upColor: UP,
    downColor: DOWN,
    borderUpColor: UP,
    borderDownColor: DOWN,
    wickUpColor: UP,
    wickDownColor: DOWN,
    priceLineStyle: LineStyle.Dashed,
  });
  line = chart.addAreaSeries({ lineWidth: 2, priceLineStyle: LineStyle.Dashed, crosshairMarkerRadius: 4 });
  chart.subscribeCrosshairMove((p) => {
    const t = p?.time as number | undefined;
    hover.value = t !== undefined ? (bars.value.find((b) => b.time === t) ?? null) : null;
  });
  void load();
});
onBeforeUnmount(() => {
  chart?.remove();
  chart = candles = line = vols = null as any;
});

watch(() => props.symbol, () => void load());
watch(req, (a, b) => {
  if (a.interval !== b.interval || a.limit !== b.limit) void load();
  else paint();
});
watch(type, () => paint());

// Last bar follows the live mark.
watch(
  () => props.liveMarkUsd,
  (px) => {
    const list = bars.value;
    if (!px || !list.length || loading.value || !candles || !line) return;
    const step = INTERVAL_SECS[req.value.interval];
    const bucket = Math.floor(Date.now() / 1000 / step) * step;
    const last = list[list.length - 1]!;
    let cur: Bar;
    if (bucket > last.time) {
      cur = { time: bucket, open: last.close, high: Math.max(last.close, px), low: Math.min(last.close, px), close: px, volume: 0 };
      list.push(cur);
    } else {
      cur = { ...last, high: Math.max(last.high, px), low: Math.min(last.low, px), close: px };
      list[list.length - 1] = cur;
    }
    candles.update(cur as any);
    line.update({ time: cur.time as any, value: cur.close });
  },
);

function onDocClick() {
  intervalMenu.value = false;
}
onMounted(() => document.addEventListener('click', onDocClick));
onBeforeUnmount(() => document.removeEventListener('click', onDocClick));
</script>

<template>
  <div class="pxc">
    <div class="legend mono">
      <template v-if="legend">
        <span>O<b :class="legendUp ? 'up' : 'down'">{{ fmt(legend.open) }}</b></span>
        <span>H<b :class="legendUp ? 'up' : 'down'">{{ fmt(legend.high) }}</b></span>
        <span>L<b :class="legendUp ? 'up' : 'down'">{{ fmt(legend.low) }}</b></span>
        <span>C<b :class="legendUp ? 'up' : 'down'">{{ fmt(legend.close) }}</b></span>
        <span v-if="type === 'candles'">V<b :class="legendUp ? 'up' : 'down'">{{ fmtVol(legend.volume) }}</b></span>
      </template>
    </div>

    <div class="plot">
      <div ref="el" class="canvas" />
      <div v-if="error && !loading" class="overlay">
        <span>{{ error }}</span>
        <button type="button" @click="load">Retry</button>
      </div>
      <div v-else-if="loading && !bars.length" class="overlay"><span>Loading chart…</span></div>
    </div>

    <div class="controls">
      <div class="ranges" role="group" aria-label="Time range">
        <template v-if="type === 'line'">
          <button v-for="r in LINE_RANGES" :key="r" type="button" :class="{ on: lineRange === r }" @click="lineRange = r">
            <i v-if="r === 'Live'" class="live-dot" />{{ r }}
          </button>
        </template>
        <template v-else>
          <button v-for="r in CANDLE_RANGES" :key="r" type="button" :class="{ on: candleRange === r }" @click="candleRange = r">{{ r }}</button>
          <div class="ivl">
            <button type="button" class="ivl-btn" :aria-expanded="intervalMenu" aria-label="Bar size" @click.stop="intervalMenu = !intervalMenu">
              {{ candleInterval }}
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="m6 9 6 6 6-6" /></svg>
            </button>
            <div v-if="intervalMenu" class="ivl-menu" role="menu">
              <button
                v-for="i in INTERVALS"
                :key="i"
                type="button"
                role="menuitemradio"
                :aria-checked="candleInterval === i"
                :disabled="!allowedIntervals.includes(i)"
                :class="{ on: candleInterval === i }"
                @click.stop="candleInterval = i; intervalMenu = false"
              >
                {{ i }}
              </button>
            </div>
          </div>
        </template>
      </div>

      <div class="types" role="group" aria-label="Chart type">
        <button type="button" :class="{ on: type === 'line' }" aria-label="Line chart" title="Line" @click="type = 'line'">
          <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3v18h18" /><path d="m7 15 4-5 4 3 5-7" /></svg>
        </button>
        <button type="button" :class="{ on: type === 'candles' }" aria-label="Candlestick chart" title="Candles" @click="type = 'candles'">
          <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M7 3v4M7 15v6M17 3v3M17 14v7" /><rect x="4.5" y="7" width="5" height="8" rx="1" /><rect x="14.5" y="6" width="5" height="8" rx="1" /></svg>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.pxc {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.legend {
  display: flex;
  gap: 10px;
  height: 20px;
  align-items: center;
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
}
.legend b {
  font-weight: 500;
  margin-left: 2px;
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
.plot {
  position: relative;
  height: var(--chart-h, 330px);
}
.canvas {
  position: absolute;
  inset: 0;
}
.overlay {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--jn-text-subtle);
  font-size: var(--jn-text-sm);
}
.overlay button {
  border: 0;
  border-radius: 999px;
  padding: 5px 12px;
  background: var(--jn-control-bg);
  color: var(--jn-text);
  cursor: pointer;
}
.controls {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 12px;
}
.ranges {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-wrap: wrap;
}
.ranges > button,
.ivl-btn {
  border: 0;
  background: transparent;
  color: var(--jn-text-subtle);
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  padding: 6px 9px;
  border-radius: 8px;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.ranges > button:hover,
.ivl-btn:hover {
  color: var(--jn-text);
}
.ranges > button.on {
  color: var(--jn-text);
}
.live-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #ef4444;
  box-shadow: 0 0 0 3px rgb(239 68 68 / 0.2);
}
.ivl {
  position: relative;
  margin-left: 6px;
}
.ivl-btn {
  color: var(--jn-text);
  border: 1px solid var(--jn-edge);
  padding: 5px 10px;
}
.ivl-menu {
  position: absolute;
  bottom: calc(100% + 6px);
  left: 0;
  z-index: 10;
  display: flex;
  flex-direction: column;
  min-width: 84px;
  padding: 6px;
  border-radius: 12px;
  background: #17171c;
  border: 1px solid var(--jn-edge);
  box-shadow: 0 14px 30px -10px rgb(0 0 0 / 0.7);
}
.ivl-menu button {
  border: 0;
  background: transparent;
  color: var(--jn-text);
  text-align: left;
  font: inherit;
  font-size: var(--jn-text-sm);
  padding: 6px 10px;
  border-radius: 8px;
  cursor: pointer;
}
.ivl-menu button:hover:not(:disabled),
.ivl-menu button.on {
  background: var(--jn-control-bg);
}
.ivl-menu button:disabled {
  opacity: 0.35;
  cursor: default;
}
.types {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  border-radius: 999px;
  background: var(--jn-control-bg);
  border: 1px solid var(--jn-edge);
}
.types button {
  border: 0;
  background: transparent;
  color: var(--jn-text-subtle);
  width: 38px;
  height: 30px;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
}
.types button.on {
  background: var(--jn-surface-hover, #222);
  color: var(--jn-text);
}
</style>
