<script setup lang="ts">
import { createChart, type IChartApi, type ISeriesApi, ColorType } from 'lightweight-charts';
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';

const props = defineProps<{
  symbol: 'SOL' | 'BTC' | 'ETH';
  liveMarkUsd: number | null;
}>();

const containerRef = ref<HTMLElement | null>(null);
const loading = ref(false);
let chart: IChartApi | null = null;
let candleSeries: ISeriesApi<'Candlestick'> | null = null;
let lastBarTime = 0;

function binanceSymbol(sym: string): string {
  if (sym === 'BTC') return 'BTCUSDT';
  if (sym === 'ETH') return 'ETHUSDT';
  return 'SOLUSDT';
}

async function loadCandles() {
  if (!candleSeries) return;
  loading.value = true;
  try {
    const res = await fetch(
      `https://api.binance.com/api/v3/klines?symbol=${binanceSymbol(props.symbol)}&interval=15m&limit=120`,
    );
    if (!res.ok) return;
    const rows = (await res.json()) as any[][];
    const bars = rows.map((r) => ({
      time: Math.floor(Number(r[0]) / 1000) as any,
      open: Number(r[1]),
      high: Number(r[2]),
      low: Number(r[3]),
      close: Number(r[4]),
    }));
    if (bars.length > 0) {
      lastBarTime = Number(bars[bars.length - 1]!.time);
      candleSeries.setData(bars);
      chart?.timeScale().fitContent();
    }
  } catch {
    // Graceful silent fallback if offline.
  } finally {
    loading.value = false;
  }
}

onMounted(() => {
  if (!containerRef.value) return;
  chart = createChart(containerRef.value, {
    autoSize: true,
    layout: {
      background: { type: ColorType.Solid, color: '#10141A' },
      textColor: '#8B98A9',
      fontFamily: "'JetBrains Mono', monospace",
    },
    grid: {
      vertLines: { color: '#171C24' },
      horzLines: { color: '#171C24' },
    },
    rightPriceScale: {
      borderColor: '#222936',
    },
    timeScale: {
      borderColor: '#222936',
      timeVisible: true,
    },
    crosshair: {
      vertLine: { color: '#323C4E' },
      horzLine: { color: '#323C4E' },
    },
  });

  candleSeries = chart.addCandlestickSeries({
    upColor: '#10B981',
    downColor: '#F43F5E',
    borderUpColor: '#10B981',
    borderDownColor: '#F43F5E',
    wickUpColor: '#10B981',
    wickDownColor: '#F43F5E',
  });

  void loadCandles();
});

watch(() => props.symbol, () => {
  void loadCandles();
});

watch(
  () => props.liveMarkUsd,
  (price) => {
    if (!candleSeries || !price || !lastBarTime) return;
    candleSeries.update({
      time: lastBarTime as any,
      open: price,
      high: price,
      low: price,
      close: price,
    });
  },
);

onBeforeUnmount(() => {
  chart?.remove();
  chart = null;
  candleSeries = null;
});
</script>

<template>
  <div class="chart-wrap">
    <div ref="containerRef" class="chart-canvas" />
    <span v-if="loading" class="chart-status text-dim">Loading candles...</span>
  </div>
</template>

<style scoped>
.chart-wrap {
  position: relative;
  width: 100%;
  height: 390px;
  background: var(--bg-panel);
  border-radius: var(--radius-md);
  overflow: hidden;
}

.chart-canvas {
  width: 100%;
  height: 100%;
}

.chart-status {
  position: absolute;
  top: 12px;
  left: 14px;
  font-size: var(--text-sm);
}
</style>
