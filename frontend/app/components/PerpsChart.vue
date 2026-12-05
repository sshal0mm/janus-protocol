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

export interface ChartPreviewLines {
  entry?: number | null;
  stopLoss?: number | null;
  takeProfit?: number | null;
  liquidation?: number | null;
}

const props = defineProps<{
  symbol: 'SOL' | 'BTC' | 'ETH';
  liveMarkUsd: number | null;
  previewLines?: ChartPreviewLines | null;
}>();

const api = useJanusApi();

const timeframes = ['1m', '5m', '15m', '1h', '4h', '1d'] as const;
type Timeframe = (typeof timeframes)[number];

const timeframe = ref<Timeframe>('15m');
const feedSource = ref<'jupiter' | 'binance' | '--'>('--');
const loading = ref(false);
const hoverBar = ref<{ open: number; high: number; low: number; close: number } | null>(null);

const containerRef = ref<HTMLElement | null>(null);
let chart: IChartApi | null = null;
let candleSeries: ISeriesApi<'Candlestick'> | null = null;
let volumeSeries: ISeriesApi<'Histogram'> | null = null;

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
      color: 'rgba(244, 244, 246, 0.55)',
      lineWidth: 1,
      lineStyle: LineStyle.Dashed,
      axisLabelVisible: true,
      title: 'Entry',
    });
  }
  if (lines.takeProfit && lines.takeProfit > 0) {
    tpLine = candleSeries.createPriceLine({
      price: lines.takeProfit,
      color: '#16FF93',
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
      color: '#A63EFF',
      lineWidth: 1,
      lineStyle: LineStyle.Dashed,
      axisLabelVisible: true,
      title: 'Liq',
    });
  }
}

async function loadCandles() {
  if (!candleSeries || !volumeSeries) return;
  loading.value = true;
  try {
    const res = await api.getPerpsCandles(props.symbol, timeframe.value, 140);
    feedSource.value = res.source === 'jupiter' ? 'jupiter' : 'binance';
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
        color: c.close >= c.open ? 'rgba(22, 255, 147, 0.24)' : 'rgba(251, 113, 133, 0.24)',
      });
    }

    if (bars.length > 0) {
      currentBar = { ...bars[bars.length - 1]! };
      hoverBar.value = currentBar;
      candleSeries.setData(bars as any);
      volumeSeries.setData(vols as any);
      chart?.timeScale().fitContent();
      syncPriceLines();
    }
  } catch {
    // Keep last visible bars cleanly if upstream fails briefly.
  } finally {
    loading.value = false;
  }
}

onMounted(() => {
  if (!containerRef.value) return;
  chart = createChart(containerRef.value, {
    autoSize: true,
    layout: {
      background: { type: ColorType.Solid, color: '#0B0B0E' },
      textColor: '#A3A3AB',
      fontFamily: "'Geist Mono', monospace",
    },
    grid: {
      vertLines: { color: 'rgba(255, 255, 255, 0.035)' },
      horzLines: { color: 'rgba(255, 255, 255, 0.035)' },
    },
    rightPriceScale: {
      borderColor: 'rgba(255, 255, 255, 0.08)',
      scaleMargins: { top: 0.08, bottom: 0.22 },
    },
    timeScale: {
      borderColor: 'rgba(255, 255, 255, 0.08)',
      timeVisible: true,
    },
    crosshair: {
      vertLine: { color: 'rgba(166, 62, 255, 0.45)' },
      horzLine: { color: 'rgba(22, 255, 147, 0.45)' },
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
    upColor: '#16FF93',
    downColor: '#FB7185',
    borderUpColor: '#16FF93',
    borderDownColor: '#FB7185',
    wickUpColor: '#16FF93',
    wickDownColor: '#FB7185',
  });

  chart.subscribeCrosshairMove((param) => {
    if (!candleSeries || !param?.seriesData) return;
    const bar = param.seriesData.get(candleSeries) as OhlcBar | undefined;
    if (bar && typeof bar.close === 'number') {
      hoverBar.value = bar;
    } else if (currentBar) {
      hoverBar.value = currentBar;
    }
  });

  void loadCandles();
});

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
    if (!candleSeries || !price || !currentBar) return;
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
    hoverBar.value = currentBar;
  },
);

onBeforeUnmount(() => {
  chart?.remove();
  chart = null;
  candleSeries = null;
  volumeSeries = null;
});
</script>

<template>
  <div class="chart-card panel">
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

      <div v-if="hoverBar" class="ohlc-legend mono text-xs">
        <span class="text-dim">O <strong class="text-muted">{{ hoverBar.open.toFixed(2) }}</strong></span>
        <span class="text-dim">H <strong class="text-long">{{ hoverBar.high.toFixed(2) }}</strong></span>
        <span class="text-dim">L <strong class="text-short">{{ hoverBar.low.toFixed(2) }}</strong></span>
        <span class="text-dim">C <strong class="ink-bright">{{ hoverBar.close.toFixed(2) }}</strong></span>
      </div>

      <span class="feed-pill mono text-xs">
        {{ loading ? 'Loading...' : feedSource === 'jupiter' ? 'Jupiter Chart' : 'Live Feed' }}
      </span>
    </div>

    <div class="chart-wrap">
      <div ref="containerRef" class="chart-canvas" />
    </div>
  </div>
</template>

<style scoped>
.chart-card {
  overflow: hidden;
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
  border-bottom: 1px solid var(--border-subtle);
}

.tf-group > button {
  padding: 4px 9px;
  font-size: var(--text-xs);
}

.ohlc-legend {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
}

.ink-bright {
  color: var(--ink-primary);
}

.feed-pill {
  padding: 3px 9px;
  border-radius: 999px;
  background: var(--accent-purple-dim);
  color: var(--accent-purple-light);
}

.chart-wrap {
  position: relative;
  width: 100%;
  height: 390px;
}

.chart-canvas {
  width: 100%;
  height: 100%;
}
</style>
