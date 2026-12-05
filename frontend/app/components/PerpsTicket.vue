<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { formatMicroUsd, useSessionKey } from '../composables/useSessionKey';
import { signBase64TxWithKeypair } from '../composables/useSolanaWallet';

const props = defineProps<{
  symbol: 'SOL' | 'BTC' | 'ETH';
  markPriceUsd: number | null;
}>();

const emit = defineEmits<{ (e: 'open-session'): void; (e: 'executed', sig: string): void }>();

const api = useJanusApi();
const { activeSession } = useSessionKey();

const side = ref<'long' | 'short'>('long');
const inputToken = ref<'USDC' | 'SOL'>('USDC');
const riskBudgetUsd = ref(50);
const stopLossUsd = ref<number>(50);
const takeProfitUsd = ref<number | null>(null);
const maxLeverage = ref(20);
const slippageBps = ref(100);

const quoteData = ref<any>(null);
const quoteError = ref<string | null>(null);
const sizing = ref(false);
const executing = ref(false);
const execMsg = ref<string | null>(null);

watch(
  () => [props.symbol, props.markPriceUsd],
  ([_sym, mark]) => {
    if (typeof mark === 'number' && mark > 0 && (stopLossUsd.value <= 0 || Math.abs(stopLossUsd.value - mark) / mark > 0.35)) {
      stopLossUsd.value = Number(
        (side.value === 'long' ? mark * 0.92 : mark * 1.08).toFixed(2),
      );
    }
  },
  { immediate: true },
);

watch(side, (newSide) => {
  const m = props.markPriceUsd;
  if (m && m > 0) {
    stopLossUsd.value = Number((newSide === 'long' ? m * 0.92 : m * 1.08).toFixed(2));
  }
});

let quoteTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  [() => props.symbol, side, riskBudgetUsd, stopLossUsd, maxLeverage],
  () => {
    if (quoteTimer) clearTimeout(quoteTimer);
    quoteTimer = setTimeout(() => {
      void refreshSizing();
    }, 220);
  },
  { immediate: true },
);

async function refreshSizing() {
  if (!riskBudgetUsd.value || !stopLossUsd.value || riskBudgetUsd.value <= 0 || stopLossUsd.value <= 0) {
    return;
  }
  sizing.value = true;
  quoteError.value = null;
  try {
    quoteData.value = await api.sizePerpsTicket({
      asset: props.symbol,
      side: side.value,
      max_loss_budget_micro: Math.round(riskBudgetUsd.value * 1_000_000),
      stop_loss_price_micro: Math.round(stopLossUsd.value * 1_000_000),
      max_allowed_leverage_x: Number(maxLeverage.value),
    });
  } catch (err) {
    quoteData.value = null;
    quoteError.value = err instanceof Error ? err.message : String(err);
  } finally {
    sizing.value = false;
  }
}

const ticket = computed(() => quoteData.value?.ticket ?? null);
const verdict = computed(() => quoteData.value?.oracle_verdict ?? null);

async function handleSubmitOrder() {
  execMsg.value = null;
  quoteError.value = null;
  if (!activeSession.value) {
    emit('open-session');
    return;
  }
  if (!ticket.value) {
    await refreshSizing();
    if (!ticket.value) return;
  }

  executing.value = true;
  try {
    const tpsl = [];
    if (takeProfitUsd.value && takeProfitUsd.value > 0) {
      tpsl.push({
        receiveToken: inputToken.value,
        triggerPrice: String(Math.round(takeProfitUsd.value * 1_000_000)),
        requestType: 'tp',
      });
    }
    if (stopLossUsd.value > 0) {
      tpsl.push({
        receiveToken: inputToken.value,
        triggerPrice: String(Math.round(stopLossUsd.value * 1_000_000)),
        requestType: 'sl',
      });
    }

    const built = await api.buildPerpsIncrease({
      asset: props.symbol,
      inputToken: inputToken.value,
      inputTokenAmount: String(ticket.value.collateral_usd),
      side: side.value,
      maxSlippageBps: String(slippageBps.value),
      sizeUsdDelta: String(ticket.value.size_usd),
      walletAddress: activeSession.value.pubkey,
      tpsl: tpsl.length ? tpsl : undefined,
    });

    const signedB64 = signBase64TxWithKeypair(
      built.serializedTxBase64,
      activeSession.value.keypair,
      false,
    );
    const execRes = await api.executePerpsTx('increase', signedB64);
    execMsg.value = `Executed incognito ${side.value} order: ${execRes.txid}`;
    emit('executed', execRes.txid);
  } catch (err) {
    quoteError.value = err instanceof Error ? err.message : String(err);
  } finally {
    executing.value = false;
  }
}
</script>

<template>
  <aside class="ticket-card panel" aria-label="Perps Order Ticket">
    <div class="segmented side-toggle">
      <button
        type="button"
        :class="side === 'long' ? 'active-long' : ''"
        @click="side = 'long'"
      >
        Long {{ props.symbol }}
      </button>
      <button
        type="button"
        :class="side === 'short' ? 'active-short' : ''"
        @click="side = 'short'"
      >
        Short {{ props.symbol }}
      </button>
    </div>

    <div class="ticket-row">
      <span class="label">Pay / Collateral Token</span>
      <div class="segmented">
        <button type="button" :class="{ active: inputToken === 'USDC' }" @click="inputToken = 'USDC'">USDC</button>
        <button type="button" :class="{ active: inputToken === 'SOL' }" @click="inputToken = 'SOL'">SOL</button>
      </div>
    </div>

    <label class="field">
      <span>Max Loss Risk Budget (USDC)</span>
      <input v-model.number="riskBudgetUsd" type="number" min="10" step="5" class="mono" />
    </label>

    <div class="two-col">
      <label class="field">
        <span>Stop Loss Price ($)</span>
        <input v-model.number="stopLossUsd" type="number" min="0.01" step="0.1" class="mono" />
      </label>
      <label class="field">
        <span>Take Profit ($ opt)</span>
        <input v-model.number="takeProfitUsd" type="number" min="0" step="0.5" placeholder="Optional" class="mono" />
      </label>
    </div>

    <div class="two-col">
      <label class="field">
        <span>Max Leverage ({{ maxLeverage }}x)</span>
        <input v-model.number="maxLeverage" type="range" min="2" max="50" step="1" />
      </label>
      <label class="field">
        <span>Slippage (bps)</span>
        <input v-model.number="slippageBps" type="number" min="10" max="500" step="10" class="mono" />
      </label>
    </div>

    <div v-if="ticket" class="preview-box">
      <div class="preview-line">
        <span class="text-muted">Position Notional</span>
        <strong class="mono">{{ formatMicroUsd(ticket.size_usd) }}</strong>
      </div>
      <div class="preview-line">
        <span class="text-muted">Required Margin (incl. Maint)</span>
        <span class="mono">{{ formatMicroUsd(ticket.collateral_usd) }}</span>
      </div>
      <div class="preview-line">
        <span class="text-muted">Implied Leverage</span>
        <span class="mono">{{ (ticket.implied_leverage_bps / 10_000).toFixed(2) }}x</span>
      </div>
      <div class="preview-line">
        <span class="text-muted">Est. Liq Price</span>
        <strong class="mono text-brass">{{ formatMicroUsd(ticket.liquidation_price) }}</strong>
      </div>
      <div class="preview-line">
        <span class="text-muted">Open + Close + Impact Fees</span>
        <span class="mono">
          {{ formatMicroUsd(ticket.open_base_fee + ticket.close_base_fee + ticket.price_impact_fee) }}
        </span>
      </div>
      <div v-if="verdict" class="preview-line">
        <span class="text-muted">Fair-Value Oracle</span>
        <span class="mono text-long">{{ verdict.accepted_venues.length }} venues ({{ verdict.divergence_bps }} bps)</span>
      </div>
    </div>

    <button
      type="button"
      class="submit-cta"
      :class="!activeSession ? 'btn-primary' : side === 'long' ? 'btn-long' : 'btn-short'"
      :disabled="executing || sizing"
      @click="handleSubmitOrder"
    >
      {{
        !activeSession
          ? 'Unlock Incognito Session to Trade'
          : executing
            ? 'Signing & Executing...'
            : `Execute Incognito ${side === 'long' ? 'Long' : 'Short'}`
      }}
    </button>

    <p v-if="execMsg" class="text-long status-msg mono">{{ execMsg }}</p>
    <p v-if="quoteError" class="text-short status-msg">{{ quoteError }}</p>
  </aside>
</template>

<style scoped>
.ticket-card {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.side-toggle {
  width: 100%;
}

.side-toggle > button {
  flex: 1;
  padding: 9px 10px;
}

.ticket-row, .preview-line {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: var(--text-sm);
}

.label {
  color: var(--ink-secondary);
}

.field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.two-col {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px;
}

.preview-box {
  background: var(--bg-canvas);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.submit-cta {
  width: 100%;
  padding: 11px 16px;
}

.status-msg {
  margin: 0;
  font-size: var(--text-sm);
  word-break: break-word;
}
</style>
