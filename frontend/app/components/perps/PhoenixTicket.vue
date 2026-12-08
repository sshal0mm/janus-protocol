<script setup lang="ts">
import MIcon from '../ui/MIcon.vue';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useOnboarding } from '../../composables/useOnboarding';
import { useSessionKey } from '../../composables/useSessionKey';
import { perpPrice, type PhoenixBook, type PhoenixMarket } from '../../composables/usePhoenixPerps';

/**
 * Phoenix order slip, laid out like Polymarket's perps slip in Janus colours:
 * Market / Limit pills and a ⋯ menu (margin type, input type), a Long / Short switch, the amount
 * (big and centred for market orders; price + amount fields for limit), 25/50/75/Max, time in
 * force for limits, a leverage slider with its value, and one button. Costs show before it.
 */
const props = defineProps<{ market: PhoenixMarket; book: PhoenixBook | null; registered?: boolean; busy?: string | null }>();
const emit = defineEmits<{
  (e: 'open-connect'): void;
  (e: 'open-session'): void;
  (e: 'submit', order: TicketOrder): void;
}>();
export interface TicketOrder {
  symbol: string;
  side: 'long' | 'short';
  kind: 'market' | 'limit';
  marginMode: 'isolated' | 'cross';
  tif: 'gtc' | 'ioc' | 'post';
  marginUsd: number;
  leverage: number;
  sizeBase: number;
  limitPrice: number | null;
  estEntry: number;
  /** Trigger prices, placed on-chain in the same transaction as the order. */
  takeProfit: number | null;
  stopLoss: number | null;
}

const { activeSession, vaultBalances } = useSessionKey();
const { feesModalOpen, sessionModalTab, openGasOnSession } = useOnboarding();

const kind = ref<'market' | 'limit'>('market');
const side = ref<'long' | 'short'>('long');
const marginMode = ref<'isolated' | 'cross'>('isolated');
const inputType = ref<'margin' | 'notional'>('margin');
const unit = ref<'usd' | 'coin'>('usd');
const tif = ref<'gtc' | 'ioc' | 'post'>('gtc');
const amount = ref<number | null>(null);
const limitPx = ref<number | null>(null);
const maxLev = computed(() => Math.max(1, Math.round(props.market.max_leverage || 1)));
const leverage = ref(Math.min(3, maxLev.value));
// ---- optional take profit / stop loss ----
const tpslOn = ref(false);
const tpPx = ref<number | null>(null);
const slPx = ref<number | null>(null);

watch(maxLev, (m) => (leverage.value = Math.min(leverage.value, m)));
watch(
  () => props.market.symbol,
  () => {
    amount.value = null;
    limitPx.value = null;
    tpPx.value = null;
    slPx.value = null;
    leverage.value = Math.min(3, maxLev.value);
    if (props.market.isolated_only) marginMode.value = 'isolated';
  },
);

// ---- menus (⋯ and time in force) ----
const menu = ref<'none' | 'more' | 'tif'>('none');
const root = ref<HTMLElement | null>(null);
function onDocClick(e: MouseEvent) {
  if (menu.value !== 'none' && root.value && !root.value.contains(e.target as Node)) menu.value = 'none';
}
function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') menu.value = 'none';
}
onMounted(() => {
  document.addEventListener('click', onDocClick);
  document.addEventListener('keydown', onKey);
});
onBeforeUnmount(() => {
  document.removeEventListener('click', onDocClick);
  document.removeEventListener('keydown', onKey);
});
const TIF_LABEL = { gtc: 'Good Until Cancelled', ioc: 'Fill or Cancel', post: 'Post Only (Maker)' } as const;
const TIF_HINT = {
  gtc: 'Waits in the book until filled or you cancel',
  ioc: 'Fills what it can now, cancels the rest',
  post: 'Only adds to the book; lower fee',
} as const;

// ---- numbers ----
const stash = computed(() => (activeSession.value && vaultBalances.value ? vaultBalances.value.usdc : null));
const stashSol = computed(() => (activeSession.value && vaultBalances.value ? vaultBalances.value.sol : null));
const marketEntry = computed(() => {
  const b = props.book;
  const px = side.value === 'long' ? b?.best_ask : b?.best_bid;
  return px ?? props.market.mark_price ?? null;
});
const entry = computed(() => (kind.value === 'limit' && limitPx.value ? limitPx.value : marketEntry.value));
const typed = computed(() => Math.max(0, Number(amount.value) || 0));
/** What the typed number means: cash in (margin) or position size (notional), in USD or the coin. */
const typedUsd = computed(() => (unit.value === 'coin' ? typed.value * (entry.value || 0) : typed.value));
const notional = computed(() => (inputType.value === 'notional' ? typedUsd.value : typedUsd.value * leverage.value));
const margin = computed(() => (inputType.value === 'notional' ? typedUsd.value / leverage.value : typedUsd.value));
const sizeBase = computed(() => (entry.value ? notional.value / entry.value : 0));
const liqPrice = computed(() => {
  if (!entry.value || !margin.value) return null;
  const move = (1 / leverage.value) * 0.5;
  return side.value === 'long' ? entry.value * (1 - move) : entry.value * (1 + move);
});
const feeRate = computed(() => (kind.value === 'limit' && tif.value === 'post' ? props.market.maker_fee : props.market.taker_fee) || 0);
const tradeFee = computed(() => notional.value * feeRate.value);

/** Profit or loss at a trigger price for the current size. */
function pnlAt(px: number | null) {
  if (!px || !entry.value || !sizeBase.value) return null;
  return (side.value === 'long' ? px - entry.value : entry.value - px) * sizeBase.value;
}
const tpVal = computed(() => (tpslOn.value && Number(tpPx.value) > 0 ? Number(tpPx.value) : null));
const slVal = computed(() => (tpslOn.value && Number(slPx.value) > 0 ? Number(slPx.value) : null));
const tpPnl = computed(() => pnlAt(tpVal.value));
const slPnl = computed(() => pnlAt(slVal.value));
/** A long's take profit sits above entry and its stop below (a short is the mirror). */
const tpslError = computed(() => {
  const e = entry.value;
  if (!e) return null;
  const long = side.value === 'long';
  if (tpVal.value && (long ? tpVal.value <= e : tpVal.value >= e)) return `Take profit must be ${long ? 'above' : 'below'} ${perpPrice(e)}`;
  if (slVal.value && (long ? slVal.value >= e : slVal.value <= e)) return `Stop loss must be ${long ? 'below' : 'above'} ${perpPrice(e)}`;
  if (slVal.value && liqPrice.value && (long ? slVal.value <= liqPrice.value : slVal.value >= liqPrice.value))
    return 'Stop loss is past your liquidation price';
  return null;
});
/** Quick presets: TP / SL a given % move of the position away from entry. */
function presetTpsl(pct: number) {
  const e = entry.value;
  if (!e) return;
  const d = (e * pct) / 100 / leverage.value;
  const r = (v: number) => Number(v.toFixed(e >= 1000 ? 1 : e >= 1 ? 2 : 5));
  tpPx.value = r(side.value === 'long' ? e + d : e - d);
  slPx.value = r(side.value === 'long' ? e - d / 2 : e + d / 2);
}

const minSol = computed(() => (props.registered ? 0.003 : 0.015));
const tooMuch = computed(() => stash.value !== null && margin.value > stash.value);
const lowSol = computed(() => stashSol.value !== null && stashSol.value < minSol.value);

function setPct(p: number) {
  if (stash.value === null) return;
  const cash = Math.floor(stash.value * p * 100) / 100;
  let v = inputType.value === 'notional' ? cash * leverage.value : cash;
  if (unit.value === 'coin' && entry.value) v = v / entry.value;
  amount.value = unit.value === 'coin' ? Number(v.toPrecision(5)) : Math.floor(v * 100) / 100;
}
function setMid() {
  const m = props.book?.mid ?? props.market.mark_price;
  if (m) limitPx.value = Number(m.toFixed(m >= 1000 ? 1 : m >= 1 ? 2 : 5));
}
function flipUnit() {
  const e = entry.value;
  if (amount.value && e) amount.value = unit.value === 'usd' ? Number((amount.value / e).toPrecision(5)) : Math.round(amount.value * e * 100) / 100;
  unit.value = unit.value === 'usd' ? 'coin' : 'usd';
}
function onLevInput(e: Event) {
  const v = Math.round(Number((e.target as HTMLInputElement).value));
  if (Number.isFinite(v)) leverage.value = Math.min(maxLev.value, Math.max(1, v));
  (e.target as HTMLInputElement).value = String(leverage.value);
}
function pickTif(k: 'gtc' | 'ioc' | 'post') {
  tif.value = k;
  menu.value = 'none';
}

const cta = computed(() => {
  if (props.busy) return { label: props.busy, action: 'none' as const, disabled: true };
  if (!activeSession.value) return { label: 'Unlock Shield to Trade', action: 'session' as const, disabled: false };
  if (kind.value === 'limit' && !limitPx.value) return { label: 'Enter a Limit Price', action: 'none' as const, disabled: true };
  if (!typed.value) return { label: 'Enter an Amount', action: 'none' as const, disabled: true };
  if (tooMuch.value) {
    return {
      label: (stash.value ?? 0) <= 0 ? 'Fund Your Shield' : 'Add More USDC to Shield',
      action: 'fund' as const,
      disabled: false,
    };
  }
  if (lowSol.value) return { label: `Get ${minSol.value} SOL Gas in Shield`, action: 'gas' as const, disabled: false };
  if (tpslError.value) return { label: 'Check TP / SL', action: 'none' as const, disabled: true };
  return { label: 'Place Order', action: 'submit' as const, disabled: false };
});
function onCta() {
  if (cta.value.action === 'session') return emit('open-session');
  if (cta.value.action === 'fund') {
    sessionModalTab.value = 'fund';
    return emit('open-session');
  }
  if (cta.value.action === 'gas') {
    sessionModalTab.value = 'unlock';
    openGasOnSession.value = true;
    return emit('open-session');
  }
  if (cta.value.action !== 'submit' || !entry.value) return;
  emit('submit', {
    symbol: props.market.symbol,
    side: side.value,
    kind: kind.value,
    marginMode: marginMode.value,
    tif: tif.value,
    marginUsd: margin.value,
    leverage: leverage.value,
    sizeBase: sizeBase.value,
    limitPrice: kind.value === 'limit' ? limitPx.value : null,
    estEntry: entry.value,
    takeProfit: tpVal.value,
    stopLoss: slVal.value,
  });
}
const unitLabel = computed(() => (unit.value === 'usd' ? 'USD' : props.market.symbol));
const availLabel = computed(() => `$${(stash.value ?? 0).toFixed(2)} available`);
</script>

<template>
  <div ref="root" class="tk">
    <div class="tk-top">
      <div class="pills" role="tablist" aria-label="Order type">
        <button type="button" role="tab" :aria-selected="kind === 'market'" :class="{ on: kind === 'market' }" @click="kind = 'market'">Market</button>
        <button type="button" role="tab" :aria-selected="kind === 'limit'" :class="{ on: kind === 'limit' }" @click="kind = 'limit'">Limit</button>
      </div>
      <button type="button" class="more" :class="{ on: menu === 'more' }" aria-label="Order settings" :aria-expanded="menu === 'more'" @click.stop="menu = menu === 'more' ? 'none' : 'more'">
        <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.8" /><circle cx="12" cy="12" r="1.8" /><circle cx="19" cy="12" r="1.8" /></svg>
      </button>
      <div v-if="menu === 'more'" class="menu" role="menu">
        <p class="menu-h">Margin Type</p>
        <button type="button" role="menuitemradio" :aria-checked="marginMode === 'isolated'" @click="marginMode = 'isolated'; menu = 'none'">
          <span><strong>Isolated</strong><small>Funds for this position only</small></span>
          <MIcon v-if="marginMode === 'isolated'" name="check" :size="18" />
        </button>
        <button type="button" role="menuitemradio" :aria-checked="false" disabled>
          <span><strong>Cross</strong><small>Isolated margin only for now</small></span>
        </button>
        <hr />
        <p class="menu-h">Input Type</p>
        <button type="button" role="menuitemradio" :aria-checked="inputType === 'margin'" @click="inputType = 'margin'; menu = 'none'">
          <span><strong>Margin</strong><small>Enter USDC you want to trade</small></span>
          <MIcon v-if="inputType === 'margin'" name="check" :size="18" />
        </button>
        <button type="button" role="menuitemradio" :aria-checked="inputType === 'notional'" @click="inputType = 'notional'; menu = 'none'">
          <span><strong>Notional</strong><small>Enter your total position size</small></span>
          <MIcon v-if="inputType === 'notional'" name="check" :size="18" />
        </button>
      </div>
    </div>

    <div class="sides" role="group" aria-label="Direction">
      <button type="button" class="long" :class="{ on: side === 'long' }" :aria-pressed="side === 'long'" @click="side = 'long'">Long</button>
      <button type="button" class="short" :class="{ on: side === 'short' }" :aria-pressed="side === 'short'" @click="side = 'short'">Short</button>
    </div>

    <!-- Market: one big centred amount -->
    <div v-if="kind === 'market'" class="big">
      <span class="big-label">{{ inputType === 'notional' ? 'Position size' : 'Margin' }}</span>
      <div class="big-row">
        <label class="big-input">
          <span v-if="unit === 'usd'" class="big-prefix" :class="{ filled: typed > 0 }">$</span>
          <input
            v-model.number="amount"
            type="number"
            inputmode="decimal"
            min="0"
            step="any"
            placeholder="0"
            :aria-label="`Amount in ${unitLabel}`"
            :style="{ width: `${Math.max(1, String(amount ?? '').length) + 0.4}ch` }"
          />
          <span v-if="unit === 'coin'" class="big-suffix">{{ market.symbol }}</span>
        </label>
        <button type="button" class="swap" :title="`Enter in ${unit === 'usd' ? market.symbol : 'USD'}`" :aria-label="`Enter amount in ${unit === 'usd' ? market.symbol : 'USD'}`" @click="flipUnit">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 20V4M3 8l4-4 4 4M17 4v16M21 16l-4 4-4-4" /></svg>
        </button>
      </div>
      <span class="avail">{{ availLabel }}</span>
    </div>

    <!-- Limit: price + amount fields -->
    <template v-else>
      <div class="field">
        <span class="field-label">Limit Price</span>
        <div class="field-row">
          <label class="box">
            <span class="box-prefix">$</span>
            <input v-model.number="limitPx" type="number" inputmode="decimal" min="0" step="any" :placeholder="perpPrice(market.mark_price).slice(1)" aria-label="Limit price in USD" />
          </label>
          <button type="button" class="side-btn" @click="setMid">Mid</button>
        </div>
      </div>
      <div class="field">
        <span class="field-label">{{ inputType === 'notional' ? 'Position size' : 'Amount' }} <small>{{ availLabel }}</small></span>
        <div class="field-row">
          <label class="box">
            <span v-if="unit === 'usd'" class="box-prefix">$</span>
            <input v-model.number="amount" type="number" inputmode="decimal" min="0" step="any" placeholder="0" :aria-label="`Amount in ${unitLabel}`" />
          </label>
          <button type="button" class="side-btn" :title="`Enter in ${unit === 'usd' ? market.symbol : 'USD'}`" @click="flipUnit">{{ unitLabel }}</button>
        </div>
      </div>
    </template>

    <div class="chips">
      <button v-for="p in [0.25, 0.5, 0.75]" :key="p" type="button" :disabled="stash === null" @click="setPct(p)">{{ p * 100 }}%</button>
      <button type="button" :disabled="stash === null" @click="setPct(1)">Max</button>
    </div>

    <div v-if="kind === 'limit'" class="tif-wrap">
      <button type="button" class="tif" :aria-expanded="menu === 'tif'" @click.stop="menu = menu === 'tif' ? 'none' : 'tif'">
        <MIcon name="hourglass_top" :size="17" />
        <span>{{ TIF_LABEL[tif] }}</span>
        <MIcon name="expand_more" :size="18" class="tif-chev" />
      </button>
      <div v-if="menu === 'tif'" class="menu tif-menu" role="menu">
        <button v-for="k in (['gtc', 'ioc', 'post'] as const)" :key="k" type="button" role="menuitemradio" :aria-checked="tif === k" @click="pickTif(k)">
          <span><strong>{{ TIF_LABEL[k] }}</strong><small>{{ TIF_HINT[k] }}</small></span>
          <MIcon v-if="tif === k" name="check" :size="18" />
        </button>
      </div>
    </div>

    <div class="lev">
      <span class="field-label">Leverage</span>
      <div class="lev-row">
        <input
          v-model.number="leverage"
          type="range"
          min="1"
          :max="maxLev"
          step="1"
          class="lev-range"
          aria-label="Leverage"
          :style="{ '--fill': `${((leverage - 1) / Math.max(1, maxLev - 1)) * 100}%` }"
        />
        <label class="lev-box">
          <input :value="leverage" type="number" min="1" :max="maxLev" inputmode="numeric" aria-label="Leverage value" @change="onLevInput" />x
        </label>
      </div>
    </div>

    <div class="tpsl">
      <button type="button" class="tpsl-toggle" :aria-expanded="tpslOn" @click="tpslOn = !tpslOn">
        <span class="tick" :class="{ on: tpslOn }"><MIcon v-if="tpslOn" name="check" :size="14" /></span>
        Take Profit / Stop Loss
      </button>
      <template v-if="tpslOn">
        <div class="tpsl-grid">
          <label class="px-field">
            <span>Take Profit</span>
            <input v-model.number="tpPx" type="number" min="0" step="any" inputmode="decimal" placeholder="Price" />
            <small v-if="tpPnl !== null" class="up">+${{ Math.abs(tpPnl).toFixed(2) }}</small>
          </label>
          <label class="px-field">
            <span>Stop Loss</span>
            <input v-model.number="slPx" type="number" min="0" step="any" inputmode="decimal" placeholder="Price" />
            <small v-if="slPnl !== null" class="down">−${{ Math.abs(slPnl).toFixed(2) }}</small>
          </label>
        </div>
        <div class="tpsl-presets">
          <button v-for="p in [25, 50, 100]" :key="p" type="button" @click="presetTpsl(p)">{{ p }}%</button>
        </div>
        <p v-if="tpslError" class="tpsl-err">{{ tpslError }}.</p>
        <p v-else class="tpsl-note">Set on-chain with your order, in one transaction. It triggers even if you close Janus.</p>
      </template>
    </div>

    <div v-if="typed > 0" class="sum">
      <div><span>Position</span><span class="mono">${{ notional.toFixed(2) }} · {{ sizeBase.toPrecision(4) }} {{ market.symbol }}</span></div>
      <div><span>Margin ({{ marginMode }})</span><span class="mono">${{ margin.toFixed(2) }}</span></div>
      <div><span>{{ kind === 'limit' ? 'Limit price' : 'Est. entry' }}</span><span class="mono">{{ perpPrice(entry) }}</span></div>
      <div><span>Liquidation ≈</span><span class="mono liq">{{ perpPrice(liqPrice) }}</span></div>
      <div v-if="tpVal"><span>Take Profit</span><span class="mono up">{{ perpPrice(tpVal) }}</span></div>
      <div v-if="slVal"><span>Stop Loss</span><span class="mono down">{{ perpPrice(slVal) }}</span></div>
      <div><span>Phoenix fee {{ (feeRate * 100).toFixed(3) }}%</span><span class="mono">${{ tradeFee.toFixed(2) }}</span></div>
      <div><span>Network cost</span><span class="mono">{{ props.registered ? '~0.0004 SOL' : '~0.010 SOL one-time setup' }}</span></div>
    </div>

    <p v-if="activeSession && tooMuch && typed > 0" class="need-note">
      {{ (stash ?? 0) <= 0 ? 'Your Shield has $0.00 USDC. Add USDC to open a position.' : `Your Shield has $${stash!.toFixed(2)} USDC. Add $${(margin - stash!).toFixed(2)} more or lower your amount.` }}
    </p>
    <p v-else-if="activeSession && !tooMuch && lowSol && typed > 0" class="need-note">
      Your Shield needs ~{{ minSol }} SOL for fees. Convert $0.25+ USDC to SOL inside Your Shield (works at 0 SOL).
    </p>

    <button type="button" class="cta" :disabled="cta.disabled" @click="onCta">{{ cta.label }}</button>
    <p class="foot">
      Placed from your Shield on Phoenix. Your wallet never appears next to this trade.
      <button type="button" class="foot-link" @click="feesModalOpen = true">See fees &amp; steps</button>
    </p>
  </div>
</template>

<style scoped>
.tpsl {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.tpsl-toggle {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  align-self: flex-start;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  color: var(--jn-text);
  background: none;
  border: 0;
  padding: 0;
  cursor: pointer;
}
.tpsl .tick {
  width: 18px;
  height: 18px;
  border-radius: 5px;
  display: grid;
  place-items: center;
  box-shadow: inset 0 0 0 1.5px var(--jn-edge-strong);
  color: #fff;
}
.tpsl .tick.on {
  background: var(--jn-brand);
  box-shadow: none;
}
.tpsl-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.px-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--jn-control-bg);
  font-size: 11px;
  color: var(--jn-text-muted);
}
.px-field input {
  width: 100%;
  background: none;
  border: 0;
  outline: none;
  color: var(--jn-text);
  font: 600 15px var(--jn-font-mono, ui-monospace, monospace);
}
.px-field small {
  font-weight: 700;
}
.tpsl-presets {
  display: flex;
  gap: 6px;
}
.tpsl-presets button {
  flex: 1;
  height: 28px;
  border-radius: 8px;
  border: 0;
  background: var(--jn-control-bg);
  color: var(--jn-text-muted);
  font-weight: 600;
  cursor: pointer;
}
.tpsl-presets button:hover {
  background: var(--jn-control-bg-hover);
  color: var(--jn-text);
}
.tpsl-note,
.tpsl-err {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--jn-text-muted);
}
.tpsl-err {
  color: #f87171;
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
.tk {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 16px 20px 20px;
  border-radius: 24px;
  background: var(--jn-surface);
  border: 1px solid var(--jn-edge);
}
.tk-top {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.pills {
  display: flex;
  gap: 4px;
}
.pills button,
.more {
  border: 0;
  background: transparent;
  color: var(--jn-text-subtle);
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  padding: 7px 12px;
  border-radius: 999px;
  cursor: pointer;
}
.pills button:hover,
.more:hover {
  color: var(--jn-text);
}
.pills button.on {
  background: var(--jn-brand);
  color: #fff;
}
.more {
  display: inline-flex;
  padding: 6px;
}
.more.on {
  background: var(--jn-control-bg);
  color: var(--jn-text);
}
.menu {
  position: absolute;
  z-index: 20;
  top: calc(100% + 6px);
  right: 0;
  width: 250px;
  padding: 8px;
  border-radius: 16px;
  background: #17171c;
  border: 1px solid var(--jn-edge);
  box-shadow: 0 18px 40px -12px rgb(0 0 0 / 0.7);
}
.menu-h {
  margin: 6px 8px 4px;
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
}
.menu button {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--jn-text);
  text-align: left;
  font: inherit;
  cursor: pointer;
}
.menu button:hover:not(:disabled) {
  background: var(--jn-control-bg);
}
.menu button:disabled {
  opacity: 0.45;
  cursor: default;
}
.menu button span {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.menu strong {
  font-size: var(--jn-text-sm);
}
.menu small {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
}
.menu hr {
  border: 0;
  border-top: 1px solid var(--jn-divider);
  margin: 6px 4px;
}
.sides {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 4px;
  padding: 4px;
  border-radius: 999px;
  border: 1px solid var(--jn-edge);
  background: var(--jn-well-bg);
}
.sides button {
  border: 0;
  border-radius: 999px;
  padding: 9px 0;
  background: transparent;
  color: var(--jn-text-muted);
  font: inherit;
  font-weight: 700;
  cursor: pointer;
}
.sides .long.on {
  background: #15803d;
  color: #fff;
}
.sides .short.on {
  background: #b91c1c;
  color: #fff;
}
.big {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 8px 0 2px;
}
.big-label {
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
  font-weight: 600;
}
.big-row {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-left: 40px;
}
.big-input {
  display: inline-flex;
  align-items: baseline;
  font-size: 3rem;
  font-weight: 700;
  line-height: 1.1;
  color: var(--jn-text);
}
.big-prefix {
  color: var(--jn-text-subtle);
  opacity: 0.6;
}
.big-prefix.filled {
  color: var(--jn-text);
  opacity: 1;
}
.big-input input {
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  padding: 0;
  outline: none;
  min-width: 1ch;
  max-width: 7ch;
  -moz-appearance: textfield;
}
.big-input input::placeholder {
  color: var(--jn-text-subtle);
  opacity: 0.6;
}
.big-suffix {
  font-size: 1.1rem;
  margin-left: 6px;
  color: var(--jn-text-muted);
}
.swap {
  width: 28px;
  height: 28px;
  border-radius: 50%;
  border: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--jn-control-bg);
  color: var(--jn-text-muted);
  cursor: pointer;
}
.swap:hover {
  color: var(--jn-text);
  background: var(--jn-control-bg-hover);
}
.avail {
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
}
.field {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.field-label {
  display: flex;
  justify-content: space-between;
  font-size: var(--jn-text-sm);
  font-weight: 600;
}
.field-label small {
  font-weight: 500;
  color: var(--jn-text-muted);
  font-size: var(--jn-text-sm);
}
.field-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 8px;
}
.box {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 0 12px;
  border-radius: 12px;
  background: var(--jn-control-bg);
  border: 1px solid transparent;
}
.box:focus-within {
  border-color: var(--jn-brand);
}
.box-prefix {
  color: var(--jn-text-muted);
}
.box input {
  width: 100%;
  border: 0;
  background: transparent;
  color: var(--jn-text);
  font: inherit;
  padding: 10px 0;
  outline: none;
  -moz-appearance: textfield;
}
.side-btn {
  min-width: 64px;
  border: 0;
  border-radius: 12px;
  padding: 0 14px;
  background: var(--jn-control-bg);
  color: var(--jn-text);
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  cursor: pointer;
}
.side-btn:hover {
  background: var(--jn-control-bg-hover);
}
.chips {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 6px;
  margin-top: -6px;
}
.chips button {
  border: 1px solid var(--jn-edge);
  background: transparent;
  color: var(--jn-text);
  border-radius: 10px;
  padding: 7px 0;
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  cursor: pointer;
}
.chips button:hover:not(:disabled) {
  background: var(--jn-control-bg);
}
.chips button:disabled {
  opacity: 0.45;
  cursor: default;
}
.tif-wrap {
  position: relative;
}
.tif {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border: 0;
  border-radius: 12px;
  background: var(--jn-control-bg);
  color: var(--jn-text);
  font: inherit;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  cursor: pointer;
}
.tif-chev {
  margin-left: auto;
  color: var(--jn-text-subtle);
}
.tif-menu {
  left: 0;
  right: 0;
  width: auto;
}
.lev {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.lev-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 76px;
  gap: 12px;
  align-items: center;
}
.lev-range {
  width: 100%;
  appearance: none;
  height: 8px;
  border-radius: 999px;
  background: linear-gradient(90deg, #6d28d9, #a78bfa var(--fill), var(--jn-track-bg) var(--fill));
  outline: none;
}
.lev-range::-webkit-slider-thumb {
  appearance: none;
  width: 22px;
  height: 22px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 6px rgb(0 0 0 / 0.5);
  cursor: pointer;
}
.lev-range::-moz-range-thumb {
  width: 22px;
  height: 22px;
  border: 0;
  border-radius: 50%;
  background: #fff;
  cursor: pointer;
}
.lev-box {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 34px;
  padding: 0 8px;
  border-radius: 10px;
  background: var(--jn-control-bg);
  font-size: var(--jn-text-sm);
  font-weight: 600;
}
.lev-box input {
  width: 3ch;
  height: auto;
  padding: 0;
  min-height: 0;
  border: 0;
  background: transparent;
  color: var(--jn-text);
  font: inherit;
  text-align: right;
  outline: none;
  -moz-appearance: textfield;
}
.lev-box input::-webkit-inner-spin-button,
.big-input input::-webkit-inner-spin-button,
.box input::-webkit-inner-spin-button {
  appearance: none;
  margin: 0;
}
.sum {
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding: 12px;
  border-radius: 14px;
  background: var(--jn-well-bg);
  font-size: var(--jn-text-sm);
}
.sum > div {
  display: flex;
  justify-content: space-between;
  gap: 10px;
}
.sum > div > span:first-child {
  color: var(--jn-text-muted);
}
.liq {
  color: #a78bfa;
}
.cta {
  border: 0;
  border-radius: 14px;
  padding: 14px;
  font: inherit;
  font-size: var(--jn-text-body);
  font-weight: 700;
  color: #fff;
  background: var(--jn-brand);
  cursor: pointer;
}
.cta:hover:not(:disabled) {
  background: var(--jn-brand-hover);
}
.cta:disabled {
  background: var(--jn-control-bg);
  color: var(--jn-text-subtle);
  cursor: default;
}
.foot {
  margin: -6px 0 0;
  text-align: center;
  font-size: var(--jn-text-xs);
  color: var(--jn-text-subtle);
}
.need-note {
  margin: 0;
  font-size: var(--jn-text-xs);
  line-height: 1.45;
  color: #fbbf24;
}
.foot-link {
  border: 0;
  background: none;
  padding: 0 0 0 4px;
  color: #c4b5fd;
  font: inherit;
  cursor: pointer;
  text-decoration: underline;
}
</style>
