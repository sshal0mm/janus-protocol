<script setup lang="ts">
import { Activity, ShieldCheck } from 'lucide-vue-next';
import { computed, onMounted, ref } from 'vue';
import PerpsChart, { type ChartPreviewLines } from '../components/PerpsChart.vue';
import PerpsTicket from '../components/PerpsTicket.vue';
import PositionsDock from '../components/PositionsDock.vue';
import TokenIcon from '../components/TokenIcon.vue';
import { useJanusApi, usePriceStream } from '../composables/useJanusApi';

const emit = defineEmits<{ (e: 'open-session'): void }>();

const api = useJanusApi();
const { latest: wsPrices, wsConnected } = usePriceStream();

const selectedSymbol = ref<'SOL' | 'BTC' | 'ETH'>('SOL');
const markets = ref<any[]>([]);
const refreshKey = ref(0);
const previewLines = ref<ChartPreviewLines>({});

async function loadMarkets() {
  try {
    const res = await api.getPerpsMarkets();
    markets.value = res.markets || [];
  } catch {
    // WebSocket keeps live prices updating if initial poll fails briefly.
  }
}

onMounted(() => {
  void loadMarkets();
});

const activeMarket = computed(() =>
  markets.value.find((m) => m.symbol === selectedSymbol.value) ?? null,
);

const solPriceUsd = computed<number | null>(() => {
  if (wsPrices.value?.sol?.median_price) {
    return Number(wsPrices.value.sol.median_price) / 1_000_000;
  }
  const solMkt = markets.value.find((m) => m.symbol === 'SOL');
  return solMkt?.stats?.price ? Number(solMkt.stats.price) : null;
});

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
      <div class="segmented market-tabs">
        <button
          v-for="sym in (['SOL', 'BTC', 'ETH'] as const)"
          :key="sym"
          type="button"
          :class="{ active: selectedSymbol === sym }"
          @click="selectedSymbol = sym"
        >
          <TokenIcon :symbol="sym" :size="16" />
          <span>{{ sym }}-PERP</span>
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
            {{
              activeMarket?.stats?.priceChange24H
                ? `${Number(activeMarket.stats.priceChange24H) >= 0 ? '+' : ''}${Number(activeMarket.stats.priceChange24H).toFixed(2)}%`
                : '--'
            }}
          </span>
        </div>
        <div class="metric">
          <span class="text-dim">Borrow (L / S)</span>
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
          <span class="quorum-inline" :class="wsConnected ? 'text-long' : 'text-purple'">
            <Activity :size="13" />
            {{
              activeVerdict
                ? `${activeVerdict.accepted_venues.length} Feeds · Synced`
                : wsConnected
                  ? 'Feeds Synced'
                  : 'Syncing'
            }}
          </span>
        </div>
      </div>
    </section>

    <div class="workspace-grid">
      <div class="chart-column">
        <PerpsChart
          :symbol="selectedSymbol"
          :live-mark-usd="liveMarkUsd"
          :preview-lines="previewLines"
        />

        <div class="pool-note panel">
          <div class="pool-copy">
            <div class="pool-title">
              <ShieldCheck :size="16" class="text-accent" />
              <strong>Janus Protocol · Zero-Spread JLP Execution</strong>
            </div>
            <p class="text-muted pool-desc">
              Orders clear directly against Jupiter Perps oracle liquidity (0.06% base open/close)
              from your isolated Janus Vault with multi-feed divergence protection.
            </p>
          </div>
          <div class="pool-kpis mono" v-if="activeMarket?.pool_info">
            <span>Avail Liquidity: ${{ Number(activeMarket.pool_info.longAvailableLiquidity || 0).toLocaleString() }}</span>
            <span>Max Fill: {{ activeMarket.pool_info.maxRequestExecutionSec || '45' }}s</span>
          </div>
        </div>
      </div>

      <PerpsTicket
        :symbol="selectedSymbol"
        :mark-price-usd="liveMarkUsd"
        :sol-price-usd="solPriceUsd"
        @open-session="emit('open-session')"
        @executed="refreshKey++"
        @preview-change="(lines) => (previewLines = lines)"
      />
    </div>

    <PositionsDock :refresh-key="refreshKey" :live-prices="wsPrices" />
  </div>
</template>

<style scoped>
.perps-layout {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.market-strip {
  padding: 10px 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 14px;
}

.market-tabs > button {
  padding: 6px 12px;
}

.strip-metrics {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 22px;
}

.metric {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: var(--text-xs);
}

.mark-val {
  font-size: 1rem;
  color: var(--ink-primary);
}

.quorum-inline {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.workspace-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 370px;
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
  padding: 13px 16px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px;
  font-size: var(--text-sm);
}

.pool-title {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}

.pool-desc {
  margin: 4px 0 0;
  max-width: 68ch;
  font-size: var(--text-xs);
}

.pool-kpis {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  font-size: var(--text-xs);
  color: var(--ink-secondary);
}

@media (max-width: 980px) {
  .workspace-grid {
    grid-template-columns: 1fr;
  }
}
</style>
