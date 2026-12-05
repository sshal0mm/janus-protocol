<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import PerpsChart from '../components/PerpsChart.vue';
import PerpsTicket from '../components/PerpsTicket.vue';
import PositionsDock from '../components/PositionsDock.vue';
import { useJanusApi, usePriceStream } from '../composables/useJanusApi';

const emit = defineEmits<{ (e: 'open-session'): void }>();

const api = useJanusApi();
const { latest: wsPrices, wsConnected } = usePriceStream();

const selectedSymbol = ref<'SOL' | 'BTC' | 'ETH'>('SOL');
const markets = ref<any[]>([]);
const refreshKey = ref(0);

async function loadMarkets() {
  try {
    const res = await api.getPerpsMarkets();
    markets.value = res.markets || [];
  } catch {
    // WebSocket stream keeps live prices updated even if markets poll fails.
  }
}

onMounted(() => {
  void loadMarkets();
});

const activeMarket = computed(() =>
  markets.value.find((m) => m.symbol === selectedSymbol.value) ?? null,
);

const liveMarkUsd = computed<number | null>(() => {
  const key = selectedSymbol.value.toLowerCase() as 'sol' | 'btc' | 'eth';
  const wsVerdict = wsPrices.value?.[key];
  if (wsVerdict?.median_price) {
    return Number(wsVerdict.median_price) / 1_000_000;
  }
  if (activeMarket.value?.stats?.price) {
    return Number(activeMarket.value.stats.price);
  }
  return null;
});

const activeVerdict = computed(() => {
  const key = selectedSymbol.value.toLowerCase() as 'sol' | 'btc' | 'eth';
  return wsPrices.value?.[key] ?? null;
});
</script>

<template>
  <div class="perps-layout">
    <section class="market-strip panel" aria-label="Perpetual Market Strip">
      <div class="segmented">
        <button
          v-for="sym in (['SOL', 'BTC', 'ETH'] as const)"
          :key="sym"
          type="button"
          :class="{ active: selectedSymbol === sym }"
          @click="selectedSymbol = sym"
        >
          {{ sym }}-PERP
        </button>
      </div>

      <div class="strip-metrics mono">
        <div class="metric">
          <span class="text-dim">Mark Price</span>
          <strong class="mark-val">{{ liveMarkUsd ? `$${liveMarkUsd.toFixed(2)}` : '--' }}</strong>
        </div>
        <div class="metric">
          <span class="text-dim">24h Change</span>
          <span
            :class="Number(activeMarket?.stats?.priceChange24H || 0) >= 0 ? 'text-long' : 'text-short'"
          >
            {{ activeMarket?.stats?.priceChange24H ? `${Number(activeMarket.stats.priceChange24H).toFixed(2)}%` : '--' }}
          </span>
        </div>
        <div class="metric">
          <span class="text-dim">Long / Short Borrow</span>
          <span>
            {{ activeMarket?.pool_info?.longBorrowRatePercent || '--' }}% /
            {{ activeMarket?.pool_info?.shortBorrowRatePercent || '--' }}% hr
          </span>
        </div>
        <div class="metric">
          <span class="text-dim">JLP Utilization</span>
          <span>{{ activeMarket?.pool_info?.longUtilizationPercent || '--' }}%</span>
        </div>
        <div class="metric">
          <span class="text-dim">Oracle Quorum</span>
          <span :class="wsConnected ? 'text-long' : 'text-brass'">
            {{
              activeVerdict
                ? `${activeVerdict.accepted_venues.length} feeds · ${activeVerdict.divergence_bps} bps`
                : wsConnected
                  ? 'Streaming'
                  : 'Connecting'
            }}
          </span>
        </div>
      </div>
    </section>

    <div class="workspace-grid">
      <div class="chart-column">
        <PerpsChart :symbol="selectedSymbol" :live-mark-usd="liveMarkUsd" />

        <div class="pool-note panel">
          <div>
            <strong>Jupiter Perps Oracle Pool Execution</strong>
            <p class="text-muted pool-desc">
              Orders fill against JLP pool liquidity (0.06% base open/close + linear impact) using
              your 2FA ephemeral session wallet with zero orderbook spread guessing.
            </p>
          </div>
          <div class="pool-kpis mono" v-if="activeMarket?.pool_info">
            <span>Long Liq: ${{ Number(activeMarket.pool_info.longAvailableLiquidity || 0).toLocaleString() }}</span>
            <span>Max Exec: {{ activeMarket.pool_info.maxRequestExecutionSec || '45' }}s</span>
          </div>
        </div>
      </div>

      <PerpsTicket
        :symbol="selectedSymbol"
        :mark-price-usd="liveMarkUsd"
        @open-session="emit('open-session')"
        @executed="refreshKey++"
      />
    </div>

    <PositionsDock :refresh-key="refreshKey" />
  </div>
</template>

<style scoped>
.perps-layout {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.market-strip {
  padding: 10px 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 14px;
}

.strip-metrics {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 20px;
}

.metric {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: var(--text-sm);
}

.mark-val {
  font-size: 1rem;
}

.workspace-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 360px;
  gap: 12px;
  align-items: start;
}

.chart-column {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}

.pool-note {
  padding: 12px 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
  font-size: var(--text-sm);
}

.pool-desc {
  margin: 4px 0 0;
  max-width: 65ch;
}

.pool-kpis {
  display: flex;
  gap: 14px;
  color: var(--ink-secondary);
}

@media (max-width: 980px) {
  .workspace-grid {
    grid-template-columns: 1fr;
  }
}
</style>
