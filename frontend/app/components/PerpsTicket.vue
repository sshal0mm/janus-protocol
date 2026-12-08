<script setup lang="ts">
import { ArrowUpRight, Lock, ShieldCheck, Wallet } from 'lucide-vue-next';
import { computed, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { formatMicroUsd, useSessionKey } from '../composables/useSessionKey';
import { signBase64TxWithKeypair, useSolanaWallet } from '../composables/useSolanaWallet';
import { useToast } from '../composables/useToast';
import TokenIcon from './TokenIcon.vue';
import UiSkeleton from './ui/UiSkeleton.vue';
import type { ChartPreviewLines } from './PerpsChart.vue';

const props = defineProps<{
  symbol: 'SOL' | 'BTC' | 'ETH';
  markPriceUsd: number | null;
  solPriceUsd: number | null;
}>();

const emit = defineEmits<{
  (e: 'open-connect'): void;
  (e: 'open-session'): void;
  (e: 'executed', sig: string): void;
  (e: 'preview-change', lines: ChartPreviewLines): void;
}>();

const api = useJanusApi();
const toast = useToast();
const { rootPubkey } = useSolanaWallet();
const { activeSession, vaultBalances, refreshVaultBalances } = useSessionKey();

const orderType = ref<'market' | 'limit'>('market');
const sizingMode = ref<'risk' | 'collateral'>('risk');
const side = ref<'long' | 'short'>('long');
const inputToken = ref<'USDC' | 'SOL'>('USDC');
const riskBudgetUsd = ref(50);
const collateralInputUsd = ref(65);
const limitPriceUsd = ref<number>(0);
const stopLossUsd = ref<number>(50);
const takeProfitUsd = ref<number | null>(null);
const maxLeverage = ref(20);
const slippagePercent = ref<number>(1.0);

const quoteData = ref<any>(null);
const quoteError = ref<string | null>(null);
const sizing = ref(false);
const executing = ref(false);

watch(
  () => [props.symbol, props.markPriceUsd],
  ([_sym, mark]) => {
    if (typeof mark === 'number' && mark > 0) {
      if (stopLossUsd.value <= 0 || Math.abs(stopLossUsd.value - mark) / mark > 0.35) {
        stopLossUsd.value = Number(
          (side.value === 'long' ? mark * 0.92 : mark * 1.08).toFixed(2),
        );
      }
      if (limitPriceUsd.value <= 0 || Math.abs(limitPriceUsd.value - mark) / mark > 0.45) {
        limitPriceUsd.value = Number(
          (side.value === 'long' ? mark * 0.99 : mark * 1.01).toFixed(2),
        );
      }
    }
  },
  { immediate: true },
);

watch(side, (newSide) => {
  const m = props.markPriceUsd;
  if (m && m > 0) {
    stopLossUsd.value = Number((newSide === 'long' ? m * 0.92 : m * 1.08).toFixed(2));
    limitPriceUsd.value = Number((newSide === 'long' ? m * 0.99 : m * 1.01).toFixed(2));
  }
});

const effectiveEntryPrice = computed(() =>
  orderType.value === 'limit' && limitPriceUsd.value > 0
    ? limitPriceUsd.value
    : (props.markPriceUsd ?? 0),
);

const effectiveRiskUsd = computed(() => {
  if (sizingMode.value === 'risk') return Math.max(0, Number(riskBudgetUsd.value) || 0);
  const entry = effectiveEntryPrice.value;
  const sl = Number(stopLossUsd.value) || 0;
  if (!entry || !sl || Math.abs(entry - sl) < 0.0001) return 0;
  const notional = (Number(collateralInputUsd.value) || 0) * Number(maxLeverage.value);
  return Math.max(10, Number(((notional * Math.abs(entry - sl)) / entry).toFixed(2)));
});

let quoteTimer: ReturnType<typeof setTimeout> | null = null;
watch(
  [() => props.symbol, side, effectiveRiskUsd, stopLossUsd, maxLeverage],
  () => {
    if (quoteTimer) clearTimeout(quoteTimer);
    quoteTimer = setTimeout(() => {
      void refreshSizing();
    }, 220);
  },
  { immediate: true },
);

async function refreshSizing() {
  if (!effectiveRiskUsd.value || !stopLossUsd.value || effectiveRiskUsd.value <= 0 || stopLossUsd.value <= 0) {
    return;
  }
  sizing.value = true;
  quoteError.value = null;
  try {
    quoteData.value = await api.sizePerpsTicket({
      asset: props.symbol,
      side: side.value,
      max_loss_budget_micro: Math.round(effectiveRiskUsd.value * 1_000_000),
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

watch(
  [effectiveEntryPrice, stopLossUsd, takeProfitUsd, ticket],
  ([entry, sl, tp, t]) => {
    emit('preview-change', {
      entry: Number(entry) > 0 ? Number(entry) : null,
      stopLoss: Number(sl) > 0 ? Number(sl) : null,
      takeProfit: tp && Number(tp) > 0 ? Number(tp) : null,
      liquidation: t?.liquidation_price ? Number(t.liquidation_price) / 1_000_000 : null,
    });
  },
  { immediate: true },
);

const rewardToRisk = computed(() => {
  const entry = effectiveEntryPrice.value;
  const tp = takeProfitUsd.value;
  const sl = stopLossUsd.value;
  if (!entry || !tp || !sl) return null;
  const risk = Math.abs(entry - sl);
  const reward = side.value === 'long' ? tp - entry : entry - tp;
  if (risk <= 0 || reward <= 0) return null;
  return (reward / risk).toFixed(2);
});

const payEstimateLabel = computed(() => {
  if (!ticket.value) return '--';
  const usd = Number(ticket.value.collateral_usd) / 1_000_000;
  if (inputToken.value === 'USDC') return `${usd.toFixed(2)} USDC`;
  const solPx = props.solPriceUsd || (props.symbol === 'SOL' ? props.markPriceUsd : 0) || 0;
  if (solPx <= 0) return `$${usd.toFixed(2)} in SOL`;
  return `${(usd / solPx).toFixed(4)} SOL`;
});

function applyBalancePercent(pct: number) {
  const availUsd =
    inputToken.value === 'USDC'
      ? (vaultBalances.value?.usdc ?? 0)
      : (vaultBalances.value?.sol ?? 0) * (props.solPriceUsd || 0);
  const target = Math.max(10, Number((availUsd * pct).toFixed(2)));
  if (sizingMode.value === 'risk') {
    riskBudgetUsd.value = target;
  } else {
    collateralInputUsd.value = target;
  }
}

function buildAtomicInputAmount(): string {
  const collateralUsdMicro = Number(ticket.value.collateral_usd);
  if (inputToken.value === 'USDC') {
    return String(Math.round(collateralUsdMicro));
  }
  const solPx = props.solPriceUsd || (props.symbol === 'SOL' ? props.markPriceUsd : 0);
  if (!solPx || solPx <= 0) {
    throw new Error('Live SOL price unavailable to convert collateral to SOL lamports');
  }
  const collateralUsd = collateralUsdMicro / 1_000_000;
  return String(Math.round((collateralUsd / solPx) * 1_000_000_000));
}

async function handleSubmitOrder() {
  quoteError.value = null;
  if (!rootPubkey.value) {
    emit('open-connect');
    return;
  }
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
    const inputTokenAmount = buildAtomicInputAmount();
    const maxSlippageBps = String(Math.round(Number(slippagePercent.value) * 100));

    if (orderType.value === 'limit') {
      if (!limitPriceUsd.value || limitPriceUsd.value <= 0) {
        throw new Error('Enter a valid Limit Trigger Price');
      }
      const built = await api.buildPerpsLimitOrder({
        asset: props.symbol,
        inputToken: inputToken.value,
        inputTokenAmount,
        side: side.value,
        triggerPrice: String(Math.round(limitPriceUsd.value * 1_000_000)),
        sizeUsdDelta: String(ticket.value.size_usd),
        walletAddress: activeSession.value.pubkey,
      });
      const signedB64 = signBase64TxWithKeypair(
        built.serializedTxBase64,
        activeSession.value.keypair,
        false,
      );
      const execRes = await api.executePerpsTx('create-limit-order', signedB64);
      toast.success(
        `${props.symbol}-PERP Limit Order Active`,
        `Placed via Janus Shield #${activeSession.value.index}`,
        execRes.txid,
      );
      emit('executed', execRes.txid);
    } else {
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
        inputTokenAmount,
        side: side.value,
        maxSlippageBps,
        sizeUsdDelta: String(ticket.value.size_usd),
        walletAddress: activeSession.value.pubkey,
        tpsl: tpsl.length ? tpsl : undefined,
      });

      const signedB64 = signBase64TxWithKeypair(
        built.serializedTxBase64,
        activeSession.value.keypair,
        false,
      );
      const execRes = await api.executePerpsTx('increase-position', signedB64);
      toast.success(
        `${props.symbol}-PERP ${side.value === 'long' ? 'Long' : 'Short'} Executed`,
        `Signed by Janus Shield #${activeSession.value.index}`,
        execRes.txid,
      );
      void refreshVaultBalances(api.getWalletBalances);
      emit('executed', execRes.txid);
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    quoteError.value = msg;
    toast.error('Order Failed', msg);
  } finally {
    executing.value = false;
  }
}
</script>

<template>
  <aside class="ticket-card jn-card" aria-label="Perps Order Ticket">
    <div class="top-row">
      <div class="segmented grow-tabs">
        <button type="button" :class="{ active: orderType === 'market' }" @click="orderType = 'market'">
          Market
        </button>
        <button type="button" :class="{ active: orderType === 'limit' }" @click="orderType = 'limit'">
          Limit
        </button>
      </div>

      <div class="segmented">
        <button
          type="button"
          :class="{ active: sizingMode === 'risk' }"
          @click="sizingMode = 'risk'"
          title="Size position automatically from max stop-loss risk budget"
        >
          Risk
        </button>
        <button
          type="button"
          :class="{ active: sizingMode === 'collateral' }"
          @click="sizingMode = 'collateral'"
          title="Size position from collateral and target leverage"
        >
          Margin
        </button>
      </div>
    </div>

    <div class="segmented side-toggle">
      <button type="button" :class="side === 'long' ? 'active-long' : ''" @click="side = 'long'">
        Long {{ props.symbol }}
      </button>
      <button type="button" :class="side === 'short' ? 'active-short' : ''" @click="side = 'short'">
        Short {{ props.symbol }}
      </button>
    </div>

    <div class="ticket-row">
      <span class="label">Pay / Settle With</span>
      <div class="segmented">
        <button type="button" :class="{ active: inputToken === 'USDC' }" @click="inputToken = 'USDC'">
          <TokenIcon symbol="USDC" :size="14" /> USDC
        </button>
        <button type="button" :class="{ active: inputToken === 'SOL' }" @click="inputToken = 'SOL'">
          <TokenIcon symbol="SOL" :size="14" /> SOL
        </button>
      </div>
    </div>

    <div class="balance-line text-xs">
      <span class="text-dim">Janus Shield Available</span>
      <span class="mono text-muted">
        <template v-if="activeSession && vaultBalances">
          {{ inputToken === 'USDC' ? `${vaultBalances.usdc.toFixed(2)} USDC` : `${vaultBalances.sol.toFixed(4)} SOL` }}
        </template>
        <template v-else-if="activeSession">Syncing...</template>
        <template v-else-if="rootPubkey">Shield Locked</template>
        <template v-else>Not Connected</template>
      </span>
    </div>

    <div v-if="sizingMode === 'risk'" class="jn-field">
      <div class="label-row">
        <span>Max Loss Risk</span>
        <div class="pct-pills mono">
          <button v-for="p in [0.25, 0.5, 0.75, 1]" :key="p" type="button" @click="applyBalancePercent(p)">
            {{ p * 100 }}%
          </button>
        </div>
      </div>
      <div class="unit-input">
        <input v-model.number="riskBudgetUsd" type="number" min="10" step="5" class="mono" />
        <span class="unit-tag mono">USD</span>
      </div>
    </div>

    <div v-else class="jn-field">
      <div class="label-row">
        <span>Margin Deposit</span>
        <div class="pct-pills mono">
          <button v-for="p in [0.25, 0.5, 0.75, 1]" :key="p" type="button" @click="applyBalancePercent(p)">
            {{ p * 100 }}%
          </button>
        </div>
      </div>
      <div class="unit-input">
        <input v-model.number="collateralInputUsd" type="number" min="10" step="5" class="mono" />
        <span class="unit-tag mono">USD</span>
      </div>
    </div>

    <label v-if="orderType === 'limit'" class="jn-field">
      <span>Limit Trigger Price</span>
      <div class="unit-input">
        <input v-model.number="limitPriceUsd" type="number" min="0.01" step="0.1" class="mono" />
        <span class="unit-tag mono">$</span>
      </div>
    </label>

    <div class="two-col">
      <label class="jn-field">
        <span>Stop Loss</span>
        <div class="unit-input">
          <input v-model.number="stopLossUsd" type="number" min="0.01" step="0.1" class="mono" />
          <span class="unit-tag mono">$</span>
        </div>
      </label>
      <label class="jn-field">
        <span>Take Profit</span>
        <div class="unit-input">
          <input
            v-model.number="takeProfitUsd"
            type="number"
            min="0"
            step="0.5"
            placeholder="Optional"
            class="mono"
          />
          <span class="unit-tag mono">$</span>
        </div>
      </label>
    </div>

    <div class="two-col slider-row">
      <label class="jn-field">
        <span class="label-row">
          <span>Max Leverage</span>
          <strong class="mono text-accent">{{ maxLeverage }}x</strong>
        </span>
        <input v-model.number="maxLeverage" type="range" min="2" max="50" step="1" />
        <div class="lev-ticks mono">
          <button
            v-for="x in [2, 10, 25, 50]"
            :key="x"
            type="button"
            :class="{ active: maxLeverage === x }"
            @click="maxLeverage = x"
          >
            {{ x }}x
          </button>
        </div>
      </label>

      <div class="jn-field">
        <span class="label-row">
          <span>Slippage</span>
          <span class="mono text-muted">{{ slippagePercent.toFixed(1) }}%</span>
        </span>
        <div class="segmented slip-pills">
          <button
            v-for="s in [0.5, 1.0, 2.0]"
            :key="s"
            type="button"
            :class="{ active: slippagePercent === s }"
            @click="slippagePercent = s"
          >
            {{ s }}%
          </button>
        </div>
      </div>
    </div>

    <div v-if="sizing && !ticket" class="preview-band jn-well preview-pad">
      <UiSkeleton width="100%" height="14px" />
      <UiSkeleton width="84%" height="14px" />
      <UiSkeleton width="72%" height="14px" />
    </div>

    <div v-else-if="ticket" class="preview-band jn-well preview-pad">
      <div class="preview-line">
        <span class="text-muted">Position Notional</span>
        <strong class="mono">{{ formatMicroUsd(ticket.size_usd) }}</strong>
      </div>
      <div class="preview-line">
        <span class="text-muted">Pay Amount ({{ inputToken }})</span>
        <span class="mono">{{ payEstimateLabel }}</span>
      </div>
      <div class="preview-line">
        <span class="text-muted">Effective Leverage</span>
        <span class="mono">{{ (ticket.implied_leverage_bps / 10_000).toFixed(2) }}x</span>
      </div>
      <div class="preview-line">
        <span class="text-muted">Est. Liquidation</span>
        <strong class="mono text-purple">{{ formatMicroUsd(ticket.liquidation_price) }}</strong>
      </div>
      <div v-if="rewardToRisk" class="preview-line">
        <span class="text-muted">Reward : Risk</span>
        <strong class="mono text-long">{{ rewardToRisk }}R</strong>
      </div>
      <div class="preview-line">
        <span class="text-muted">Est. Total Fees</span>
        <span class="mono">
          {{ formatMicroUsd(ticket.open_base_fee + ticket.close_base_fee + ticket.price_impact_fee) }}
        </span>
      </div>
      <div v-if="verdict" class="preview-line">
        <span class="text-muted">Oracle Consensus</span>
        <span class="mono text-long">{{ verdict.accepted_venues.length }} Feeds · Live</span>
      </div>
    </div>

    <button
      type="button"
      class="submit-cta"
      :class="
        !rootPubkey || !activeSession
          ? 'btn-primary'
          : side === 'long'
            ? 'btn-long'
            : 'btn-short'
      "
      :disabled="executing || sizing"
      @click="handleSubmitOrder"
    >
      <Wallet v-if="!rootPubkey" :size="15" />
      <Lock v-else-if="!activeSession" :size="15" />
      <ShieldCheck v-else :size="15" />
      <span>
        {{
          !rootPubkey
            ? 'Connect Wallet'
            : !activeSession
              ? 'Unlock Shield'
              : executing
                ? 'Signing & Dispatching...'
                : orderType === 'limit'
                  ? `Place ${side === 'long' ? 'Long' : 'Short'} Limit`
                  : `Open ${side === 'long' ? 'Long' : 'Short'}`
        }}
      </span>
      <ArrowUpRight v-if="activeSession && !executing" :size="15" />
    </button>

    <p v-if="quoteError" class="text-short status-msg">{{ quoteError }}</p>
  </aside>
</template>

<style scoped>
.ticket-card {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 11px;
}

.top-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.grow-tabs {
  flex: 1;
}

.grow-tabs > button {
  flex: 1;
}

.side-toggle {
  width: 100%;
}

.side-toggle > button {
  flex: 1;
  padding: 9px 10px;
}

.ticket-row,
.preview-line,
.balance-line,
.label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: var(--jn-text-sm);
}

.label {
  color: var(--jn-text-muted);
}

.pct-pills {
  display: inline-flex;
  gap: 4px;
}

.pct-pills button,
.lev-ticks button {
  padding: 2px 7px;
  font-size: var(--jn-text-xs);
  border-radius: var(--jn-r-xs);
  color: var(--jn-text-muted);
}

.lev-ticks {
  display: flex;
  justify-content: space-between;
  gap: 4px;
  margin-top: 2px;
}

.lev-ticks button {
  flex: 1;
}

.lev-ticks button.active {
  background-color: var(--jn-brand-tint);
  border-color: var(--jn-brand-tint-edge);
  color: var(--jn-brand-text);
}

.unit-input {
  display: flex;
  align-items: center;
  background-color: var(--jn-well-bg);
  border: 1px solid var(--jn-edge);
  border-radius: var(--jn-r-control);
  padding-right: 10px;
}

.unit-input:focus-within {
  border-color: var(--jn-brand);
  background-color: var(--jn-control-bg);
}

.unit-input input {
  border: 0;
  background: transparent;
  padding: 9px 8px 9px 12px;
}

.unit-tag {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
  flex-shrink: 0;
}

.two-col {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px;
}

.slider-row {
  align-items: start;
}

.slip-pills {
  width: 100%;
}

.slip-pills > button {
  flex: 1;
  padding: 5px 6px;
  font-size: var(--jn-text-xs);
}

.preview-band {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.preview-pad {
  padding: 11px 12px;
}

.submit-cta {
  width: 100%;
  padding: 11px 16px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  border-radius: var(--jn-r-control);
}

.status-msg {
  margin: 0;
  font-size: var(--jn-text-sm);
  word-break: break-word;
}
</style>
