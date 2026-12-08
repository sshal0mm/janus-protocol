<script setup lang="ts">
import {
  ColorType,
  LineStyle,
  createChart,
  type IChartApi,
  type IPriceLine,
  type ISeriesApi,
} from 'lightweight-charts';
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import UiSkeleton from './ui/UiSkeleton.vue';
import UiStateBlock from './ui/UiStateBlock.vue';

export interface ChartPreviewLines {
  entry?: number | null;
  stopLoss?: number | null;
  takeProfit?: number | null;
  liquidation?: number | null;
}

const props = defineProps<{
  symbol: string;
  liveMarkUsd: number | null;
  previewLines?: ChartPreviewLines | null;
  /** Where candles come from: Phoenix (proxied by janus-api) or the legacy Jupiter feed. */
  source?: 'phoenix' | 'jupiter';
  /** Flat look (no card frame) with a line / candles switch, like Polymarket's perps chart. */
  flat?: boolean;
}>();

const chartType = ref<'line' | 'candles'>(props.flat ? 'line' : 'candles');

/** Decimals that keep a price readable from $0.0001 tokens to $40,000 BTC. */
function precisionFor(p: number): number {
  if (!Number.isFinite(p) || p <= 0) return 2;
  if (p >= 1000) return 1;
  if (p >= 1) return 2;
  if (p >= 0.1) return 4;
  if (p >= 0.001) return 5;
  return 7;
}
const pricePrecision = ref(2);
const fmtPx = (v: number) => v.toFixed(pricePrecision.value);

const api = useJanusApi();

const timeframes = ['1m', '5m', '15m', '1h', '4h', '1d'] as const;
type Timeframe = (typeof timeframes)[number];

const timeframe = ref<Timeframe>('15m');
const feedSource = ref<'jupiter' | 'binance' | 'phoenix' | '--'>('--');
const loading = ref(false);
const chartError = ref<string | null>(null);
const hoverBar = ref<{ open: number; high: number; low: number; close: number } | null>(null);

const containerRef = ref<HTMLElement | null>(null);
let chart: IChartApi | null = null;
let candleSeries: ISeriesApi<'Candlestick'> | null = null;
let volumeSeries: ISeriesApi<'Histogram'> | null = null;
let lineSeries: ISeriesApi<'Area'> | null = null;
const barsByTime = new Map<number, OhlcBar>();
const lineUp = ref(true);
let loadSeq = 0;

interface OhlcBar {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
}
let currentBar: OhlcBar | null = null;

let entryLine: IPriceLine | null = null;
let tpLine: IPriceLine | null = null;
let slLine: IPriceLine | null = null;
let liqLine: IPriceLine | null = null;

function timeframeSeconds(tf: Timeframe): number {
  switch (tf) {
    case '1m':
      return 60;
    case '5m':
      return 300;
    case '15m':
      return 900;
    case '1h':
      return 3600;
    case '4h':
      return 14400;
    case '1d':
      return 86400;
  }
}

function clearPriceLines() {
  if (!candleSeries) return;
  if (entryLine) {
    candleSeries.removePriceLine(entryLine);
    entryLine = null;
  }
  if (tpLine) {
    candleSeries.removePriceLine(tpLine);
    tpLine = null;
  }
  if (slLine) {
    candleSeries.removePriceLine(slLine);
    slLine = null;
  }
  if (liqLine) {
    candleSeries.removePriceLine(liqLine);
    liqLine = null;
  }
}

function syncPriceLines() {
  if (!candleSeries) return;
  clearPriceLines();
  const lines = props.previewLines;
  if (!lines) return;

  if (lines.entry && lines.entry > 0) {
    entryLine = candleSeries.createPriceLine({
      price: lines.entry,
      color: 'rgba(245, 245, 245, 0.45)',
      lineWidth: 1,
      lineStyle: LineStyle.Dashed,
      axisLabelVisible: true,
      title: 'Entry',
    });
  }
  if (lines.takeProfit && lines.takeProfit > 0) {
    tpLine = candleSeries.createPriceLine({
      price: lines.takeProfit,
      color: '#14F195',
      lineWidth: 1,
      lineStyle: LineStyle.Dotted,
      axisLabelVisible: true,
      title: 'TP',
    });
  }
  if (lines.stopLoss && lines.stopLoss > 0) {
    slLine = candleSeries.createPriceLine({
      price: lines.stopLoss,
      color: '#FB7185',
      lineWidth: 1,
      lineStyle: LineStyle.Solid,
      axisLabelVisible: true,
      title: 'SL',
    });
  }
  if (lines.liquidation && lines.liquidation > 0) {
    liqLine = candleSeries.createPriceLine({
      price: lines.liquidation,
      color: '#7C3AED',
      lineWidth: 1,
      lineStyle: LineStyle.Dashed,
      axisLabelVisible: true,
      title: 'Liq',
    });
  }
}

async function loadCandles() {
  if (!candleSeries || !volumeSeries) return;
  const seq = ++loadSeq;

  // Clear previous market bars immediately so stale candles never appear under a newly selected symbol
  clearPriceLines();
  candleSeries.setData([]);
  volumeSeries.setData([]);
  lineSeries?.setData([]);
  barsByTime.clear();
  currentBar = null;
  hoverBar.value = null;
  chartError.value = null;
  feedSource.value = '--';
  loading.value = true;

  try {
    const res =
      props.source === 'phoenix'
        ? await api.getPhoenixCandles(props.symbol, timeframe.value, 140)
        : await api.getPerpsCandles(props.symbol, timeframe.value, 140);
    if (seq !== loadSeq || !candleSeries || !volumeSeries) return;

    feedSource.value = res.source === 'phoenix' ? 'phoenix' : res.source === 'jupiter' ? 'jupiter' : 'binance';
    const lastClose = res.candles?.length ? res.candles[res.candles.length - 1]!.close : 0;
    pricePrecision.value = precisionFor(lastClose);
    const priceFormat = { type: 'price' as const, precision: pricePrecision.value, minMove: 1 / 10 ** pricePrecision.value };
    candleSeries.applyOptions({ priceFormat });
    lineSeries?.applyOptions({ priceFormat });
    const sorted = [...(res.candles || [])].sort((a, b) => a.time - b.time);
    const bars: OhlcBar[] = [];
    const vols: { time: any; value: number; color: string }[] = [];
    const seen = new Set<number>();

    for (const c of sorted) {
      if (seen.has(c.time)) continue;
      seen.add(c.time);
      bars.push({
        time: c.time,
        open: c.open,
        high: c.high,
        low: c.low,
        close: c.close,
      });
      vols.push({
        time: c.time as any,
        value: c.volume || 0,
        color: c.close >= c.open ? 'rgba(16, 185, 129, 0.24)' : 'rgba(251, 113, 133, 0.24)',
      });
    }

    if (bars.length === 0) {
      chartError.value = `No OHLC candles returned for ${props.symbol}-PERP (${timeframe.value}).`;
      return;
    }

    currentBar = { ...bars[bars.length - 1]! };
    hoverBar.value = currentBar;
    candleSeries.setData(bars as any);
    volumeSeries.setData(vols as any);
    for (const b of bars) barsByTime.set(b.time, b);
    lineUp.value = bars[bars.length - 1]!.close >= bars[0]!.open;
    applyLineColor();
    lineSeries?.setData(bars.map((b) => ({ time: b.time as any, value: b.close })));
    chart?.timeScale().fitContent();
    syncPriceLines();
  } catch (err) {
    if (seq !== loadSeq) return;
    chartError.value = err instanceof Error ? err.message : `Failed to load ${props.symbol}-PERP candles.`;
  } finally {
    if (seq === loadSeq) {
      loading.value = false;
    }
  }
}

onMounted(() => {
  if (!containerRef.value) return;
  chart = createChart(containerRef.value, {
    autoSize: true,
    layout: {
      background: { type: ColorType.Solid, color: '#0A0A0A' },
      textColor: '#A1A1AA',
      fontFamily: "'JetBrains Mono', monospace",
    },
    grid: {
      vertLines: { color: 'rgba(255, 255, 255, 0.035)' },
      horzLines: { color: 'rgba(255, 255, 255, 0.035)' },
    },
    rightPriceScale: {
      borderColor: 'rgba(255, 255, 255, 0.07)',
      scaleMargins: { top: 0.08, bottom: 0.22 },
    },
    timeScale: {
      borderColor: 'rgba(255, 255, 255, 0.07)',
      timeVisible: true,
    },
    crosshair: {
      vertLine: { color: 'rgba(255, 255, 255, 0.22)' },
      horzLine: { color: 'rgba(255, 255, 255, 0.22)' },
    },
  });

  volumeSeries = chart.addHistogramSeries({
    priceFormat: { type: 'volume' },
    priceScaleId: '',
  });
  volumeSeries.priceScale().applyOptions({
    scaleMargins: { top: 0.82, bottom: 0 },
  });

  candleSeries = chart.addCandlestickSeries({
    upColor: '#10B981',
    downColor: '#FB7185',
    borderUpColor: '#14F195',
    borderDownColor: '#FB7185',
    wickUpColor: '#10B981',
    wickDownColor: '#FB7185',
  });

  lineSeries = chart.addAreaSeries({
    lineWidth: 2,
    priceLineVisible: true,
    lastValueVisible: true,
    crosshairMarkerRadius: 4,
  });
  applyChartType();

  chart.subscribeCrosshairMove((param) => {
    if (!candleSeries || !param?.seriesData) return;
    const bar = (param.time !== undefined ? barsByTime.get(param.time as number) : undefined) as OhlcBar | undefined;
    if (bar && typeof bar.close === 'number') {
      hoverBar.value = bar;
    } else if (currentBar) {
      hoverBar.value = currentBar;
    }
  });

  void loadCandles();
});

function applyLineColor() {
  const c = lineUp.value ? '#22c55e' : '#ef4444';
  lineSeries?.applyOptions({
    lineColor: c,
    topColor: lineUp.value ? 'rgba(34, 197, 94, 0.22)' : 'rgba(239, 68, 68, 0.22)',
    bottomColor: 'rgba(0, 0, 0, 0)',
  });
}
function applyChartType() {
  const line = chartType.value === 'line';
  candleSeries?.applyOptions({ visible: !line });
  lineSeries?.applyOptions({ visible: line });
  volumeSeries?.applyOptions({ visible: !line });
}
watch(chartType, applyChartType);

watch([() => props.symbol, timeframe], () => {
  void loadCandles();
});

watch(
  () => props.previewLines,
  () => {
    syncPriceLines();
  },
  { deep: true },
);

watch(
  () => props.liveMarkUsd,
  (price) => {
    if (!candleSeries || !price || !currentBar || loading.value || chartError.value) return;
    const step = timeframeSeconds(timeframe.value);
    const nowBucket = Math.floor(Date.now() / 1000 / step) * step;

    if (nowBucket > currentBar.time) {
      currentBar = {
        time: nowBucket,
        open: currentBar.close,
        high: Math.max(currentBar.close, price),
        low: Math.min(currentBar.close, price),
        close: price,
      };
    } else {
      currentBar = {
        time: currentBar.time,
        open: currentBar.open,
        high: Math.max(currentBar.high, price),
        low: Math.min(currentBar.low, price),
        close: price,
      };
    }

    candleSeries.update(currentBar as any);
    lineSeries?.update({ time: currentBar.time as any, value: currentBar.close });
    barsByTime.set(currentBar.time, currentBar);
    hoverBar.value = currentBar;
  },
);

onBeforeUnmount(() => {
  chart?.remove();
  chart = null;
  candleSeries = null;
  volumeSeries = null;
  lineSeries = null;
});
</script>

<template>
  <div class="chart-card" :class="flat ? 'flat' : 'jn-card'">
    <div class="chart-toolbar">
      <div class="segmented tf-group">
        <button
          v-for="tf in timeframes"
          :key="tf"
          type="button"
          :class="{ active: timeframe === tf }"
          @click="timeframe = tf"
        >
          {{ tf }}
        </button>
      </div>

      <div v-if="hoverBar && !flat" class="ohlc-legend mono text-xs">
        <span class="text-dim">O <strong class="text-muted">{{ fmtPx(hoverBar.open) }}</strong></span>
        <span class="text-dim">H <strong class="text-long">{{ fmtPx(hoverBar.high) }}</strong></span>
        <span class="text-dim">L <strong class="text-short">{{ fmtPx(hoverBar.low) }}</strong></span>
        <span class="text-dim">C <strong class="ink-bright">{{ fmtPx(hoverBar.close) }}</strong></span>
      </div>
      <div v-else-if="loading && !flat" class="ohlc-skeleton">
        <UiSkeleton width="210px" height="14px" />
      </div>

      <div v-if="flat" class="segmented type-group" role="group" aria-label="Chart type">
        <button type="button" :class="{ active: chartType === 'line' }" aria-label="Line chart" title="Line" @click="chartType = 'line'">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3v18h18" /><path d="m7 15 4-5 4 3 5-7" /></svg>
        </button>
        <button type="button" :class="{ active: chartType === 'candles' }" aria-label="Candlestick chart" title="Candles" @click="chartType = 'candles'">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M7 3v4M7 15v6M17 3v3M17 14v7" /><rect x="4.5" y="7" width="5" height="8" rx="1" /><rect x="14.5" y="6" width="5" height="8" rx="1" /></svg>
        </button>
      </div>
      <span v-else class="feed-pill mono text-xs">
        {{
          loading
            ? 'Loading...'
            : chartError
              ? 'Feed Offline'
              : feedSource === 'phoenix'
                ? 'Phoenix'
                : feedSource === 'jupiter'
                  ? 'Jupiter Feed'
                  : 'Live Feed'
        }}
      </span>
    </div>

    <div class="chart-wrap">
      <div ref="containerRef" class="chart-canvas" />
      <div v-if="flat && hoverBar" class="ohlc-legend ohlc-overlay mono text-xs">
        <span class="text-dim">O <strong class="text-muted">{{ fmtPx(hoverBar.open) }}</strong></span>
        <span class="text-dim">H <strong class="text-long">{{ fmtPx(hoverBar.high) }}</strong></span>
        <span class="text-dim">L <strong class="text-short">{{ fmtPx(hoverBar.low) }}</strong></span>
        <span class="text-dim">C <strong class="ink-bright">{{ fmtPx(hoverBar.close) }}</strong></span>
      </div>

      <div v-if="loading && !hoverBar" class="chart-overlay">
        <div class="chart-skeleton-grid">
          <UiSkeleton width="100%" height="18px" />
          <UiSkeleton width="92%" height="220px" radius="12px" />
          <UiSkeleton width="76%" height="18px" />
        </div>
      </div>

      <div v-else-if="chartError" class="chart-overlay">
        <UiStateBlock
          kind="error"
          :title="`${props.symbol}-PERP Chart Unavailable`"
          :description="chartError"
          retry-label="Reload Candles"
          @retry="loadCandles"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.chart-card {
  display: flex;
  flex-direction: column;
}

.chart-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--jn-divider);
}

.tf-group > button {
  padding: 4px 9px;
  font-size: var(--jn-text-xs);
}

.ohlc-legend {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
}

.ohlc-skeleton {
  display: flex;
  align-items: center;
}

.ink-bright {
  color: var(--jn-text);
}

.feed-pill {
  padding: 4px 10px;
  border-radius: var(--jn-r-pill);
  background: var(--jn-control-bg);
  border: 1px solid var(--jn-edge);
  color: var(--jn-text-muted);
}

.chart-card.flat .chart-toolbar {
  padding: 0 0 10px;
  border-bottom: 0;
}
.chart-card.flat .chart-wrap {
  border-radius: 12px;
  overflow: hidden;
}
.ohlc-overlay {
  position: absolute;
  top: 8px;
  left: 12px;
  z-index: 3;
  pointer-events: none;
}
.chart-card.flat .chart-toolbar {
  flex-wrap: nowrap;
}
.type-group > button {
  padding: 4px 8px;
  display: inline-flex;
}
.chart-wrap {
  position: relative;
  width: 100%;
  height: var(--chart-h, clamp(420px, 56vh, 620px));
  background-color: var(--jn-card-bg);
}

.chart-canvas {
  width: 100%;
  height: 100%;
}

.chart-overlay {
  position: absolute;
  inset: 0;
  z-index: 5;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  background-color: rgb(10 10 10 / 0.92);
}

.chart-skeleton-grid {
  width: 100%;
  max-width: 680px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
</style>
