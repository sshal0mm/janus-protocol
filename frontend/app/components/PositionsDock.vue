<script setup lang="ts">
import { ArrowUpRight, Pencil, RefreshCw, ShieldCheck, XCircle } from 'lucide-vue-next';
import { ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { useSessionKey } from '../composables/useSessionKey';
import { signBase64TxWithKeypair } from '../composables/useSolanaWallet';

const props = defineProps<{
  refreshKey: number;
  livePrices?: { sol?: any; btc?: any; eth?: any } | null;
}>();

const api = useJanusApi();
const { activeSession, refreshVaultBalances } = useSessionKey();

const tab = ref<'positions' | 'orders' | 'history'>('positions');
const positions = ref<any[]>([]);
const limitOrders = ref<any[]>([]);
const trades = ref<any[]>([]);
const loading = ref(false);
const busyRow = ref<string | null>(null);
const editingPos = ref<string | null>(null);
const editTpUsd = ref<number | null>(null);
const editSlUsd = ref<number | null>(null);
const actionMsg = ref<string | null>(null);
const actionErr = ref<string | null>(null);

function markForAsset(asset: string, fallback: any): number {
  const k = String(asset || '').toLowerCase() as 'sol' | 'btc' | 'eth';
  const live = props.livePrices?.[k]?.median_price;
  if (live) return Number(live) / 1_000_000;
  return Number(fallback || 0);
}

function calcPnl(p: any): { pnlUsd: number; roePct: number } {
  const entry = Number(p.entryPriceUsd || 0);
  const size = Number(p.sizeUsd || 0);
  const coll = Number(p.collateralUsd || 0);
  const mark = markForAsset(p.asset, p.markPriceUsd);
  const fees = Number(p.openFeesUsd || 0) + Number(p.borrowFeesUsd || 0);
  let gross = Number(p.pnlAfterFeesUsd || 0);
  if (entry > 0 && size > 0 && mark > 0) {
    const dir = String(p.side).toLowerCase() === 'long' ? 1 : -1;
    gross = dir * size * ((mark - entry) / entry) - fees;
  }
  const roePct = coll > 0 ? (gross / coll) * 100 : 0;
  return { pnlUsd: gross, roePct };
}

async function refreshAll() {
  if (!activeSession.value) {
    positions.value = [];
    limitOrders.value = [];
    trades.value = [];
    return;
  }
  loading.value = true;
  try {
    const [posRes, ordRes, trRes] = await Promise.all([
      api.getPerpsPositions(activeSession.value.pubkey),
      api.getPerpsLimitOrders(activeSession.value.pubkey).catch(() => ({ dataList: [] })),
      api.getPerpsTrades(activeSession.value.pubkey),
    ]);
    positions.value = Array.isArray(posRes?.dataList) ? posRes.dataList : [];
    limitOrders.value = Array.isArray(ordRes?.dataList) ? ordRes.dataList : [];
    trades.value = Array.isArray(trRes?.dataList) ? trRes.dataList : [];
  } catch {
    // Retain last known positions smoothly.
  } finally {
    loading.value = false;
  }
}

watch(
  [activeSession, () => props.refreshKey],
  () => {
    void refreshAll();
  },
  { immediate: true },
);

async function handleClosePosition(pos: any, fraction = 1) {
  if (!activeSession.value) return;
  busyRow.value = pos.positionPubkey;
  actionMsg.value = null;
  actionErr.value = null;
  try {
    const isFull = fraction >= 0.99;
    const partialUsdMicro = isFull
      ? undefined
      : String(Math.max(1_000_000, Math.round(Number(pos.sizeUsd || 0) * fraction * 1_000_000)));
    const built = await api.buildPerpsDecrease({
      positionPubkey: pos.positionPubkey,
      receiveToken: pos.collateralToken || 'USDC',
      entirePosition: isFull,
      sizeUsdDelta: partialUsdMicro,
      maxSlippageBps: '100',
    });
    const signed = signBase64TxWithKeypair(built.serializedTxBase64, activeSession.value.keypair, false);
    const res = await api.executePerpsTx('decrease-position', signed);
    actionMsg.value = `Closed ${Math.round(fraction * 100)}% of ${pos.asset} position: ${res.txid}`;
    void refreshVaultBalances(api.getWalletBalances);
    await refreshAll();
  } catch (err) {
    actionErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    busyRow.value = null;
  }
}

async function handleCloseAll() {
  if (!activeSession.value || positions.value.length === 0) return;
  busyRow.value = 'ALL';
  actionMsg.value = null;
  actionErr.value = null;
  try {
    const built = await api.buildPerpsCloseAll(activeSession.value.pubkey);
    let count = 0;
    for (const item of built.serializedTxs || []) {
      const b64 = typeof item === 'string' ? item : item.serializedTxBase64;
      if (!b64) continue;
      const signed = signBase64TxWithKeypair(b64, activeSession.value.keypair, false);
      await api.executePerpsTx('decrease-position', signed);
      count++;
    }
    actionMsg.value = `Closed ${count} position(s) via Janus Vault.`;
    void refreshVaultBalances(api.getWalletBalances);
    await refreshAll();
  } catch (err) {
    actionErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    busyRow.value = null;
  }
}

function startEditTpsl(pos: any) {
  editingPos.value = editingPos.value === pos.positionPubkey ? null : pos.positionPubkey;
  editTpUsd.value = null;
  editSlUsd.value = null;
}

async function saveTpsl(pos: any) {
  if (!activeSession.value) return;
  const items: any[] = [];
  const recv = pos.collateralToken || 'USDC';
  if (editTpUsd.value && editTpUsd.value > 0) {
    items.push({
      receiveToken: recv,
      triggerPrice: String(Math.round(editTpUsd.value * 1_000_000)),
      requestType: 'tp',
      entirePosition: true,
    });
  }
  if (editSlUsd.value && editSlUsd.value > 0) {
    items.push({
      receiveToken: recv,
      triggerPrice: String(Math.round(editSlUsd.value * 1_000_000)),
      requestType: 'sl',
      entirePosition: true,
    });
  }
  if (!items.length) {
    actionErr.value = 'Enter a Take Profit or Stop Loss price first.';
    return;
  }

  busyRow.value = pos.positionPubkey;
  actionMsg.value = null;
  actionErr.value = null;
  try {
    const built = await api.createPerpsTpsl({
      walletAddress: activeSession.value.pubkey,
      positionPubkey: pos.positionPubkey,
      tpsl: items,
    });
    const list = Array.isArray(built?.serializedTxs)
      ? built.serializedTxs
      : built?.serializedTxBase64
        ? [built.serializedTxBase64]
        : [];
    for (const rawTx of list) {
      const b64 = typeof rawTx === 'string' ? rawTx : rawTx.serializedTxBase64;
      if (!b64) continue;
      const signed = signBase64TxWithKeypair(b64, activeSession.value.keypair, false);
      await api.executePerpsTx('create-tpsl', signed);
    }
    actionMsg.value = `Updated TP/SL orders for ${pos.asset}.`;
    editingPos.value = null;
    await refreshAll();
  } catch (err) {
    actionErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    busyRow.value = null;
  }
}
</script>

<template>
  <section class="dock panel" aria-label="Janus Vault Positions and History">
    <div class="dock-header">
      <div class="segmented">
        <button type="button" :class="{ active: tab === 'positions' }" @click="tab = 'positions'">
          Positions ({{ positions.length }})
        </button>
        <button type="button" :class="{ active: tab === 'orders' }" @click="tab = 'orders'">
          Open Orders ({{ limitOrders.length }})
        </button>
        <button type="button" :class="{ active: tab === 'history' }" @click="tab = 'history'">
          Trade History ({{ trades.length }})
        </button>
      </div>

      <div class="dock-right">
        <NuxtLink v-if="activeSession" to="/proof" class="status-pill-verified">
          <ShieldCheck :size="13" />
          <span>Verify Isolation</span>
        </NuxtLink>
        <button
          v-if="activeSession && positions.length > 0"
          type="button"
          class="close-all-btn text-short"
          :disabled="busyRow === 'ALL'"
          @click="handleCloseAll"
        >
          <XCircle :size="14" />
          <span>{{ busyRow === 'ALL' ? 'Closing...' : 'Close All' }}</span>
        </button>
        <button
          type="button"
          class="refresh-btn"
          @click="refreshAll"
          :disabled="loading || !activeSession"
        >
          <RefreshCw :size="14" :class="{ spinning: loading }" />
          <span>{{ loading ? 'Syncing' : 'Refresh' }}</span>
        </button>
      </div>
    </div>

    <div v-if="!activeSession" class="empty-state text-muted">
      Open the Janus Engine to inspect live isolated perpetual positions, open limit orders, and fills.
    </div>

    <div v-else-if="tab === 'positions'" class="table-scroll">
      <div v-if="positions.length === 0" class="empty-state text-muted">
        No open Jupiter Perps positions on Janus Vault #{{ activeSession.index }}.
      </div>
      <table v-else class="data-table">
        <thead>
          <tr>
            <th>Market</th>
            <th>Side</th>
            <th>Size</th>
            <th>Entry</th>
            <th>Mark</th>
            <th>Liq Price</th>
            <th>Fees</th>
            <th>Net PnL (ROE)</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody class="mono">
          <template v-for="p in positions" :key="p.positionPubkey">
            <tr>
              <td><strong>{{ p.asset }}</strong></td>
              <td :class="p.side === 'long' ? 'text-long' : 'text-short'">
                {{ String(p.side).toUpperCase() }} {{ p.leverage }}x
              </td>
              <td>${{ Number(p.sizeUsd || 0).toFixed(2) }}</td>
              <td>${{ Number(p.entryPriceUsd || 0).toFixed(2) }}</td>
              <td>${{ markForAsset(p.asset, p.markPriceUsd).toFixed(2) }}</td>
              <td class="text-purple">${{ Number(p.liquidationPriceUsd || 0).toFixed(2) }}</td>
              <td>${{ (Number(p.openFeesUsd || 0) + Number(p.borrowFeesUsd || 0)).toFixed(2) }}</td>
              <td :class="calcPnl(p).pnlUsd >= 0 ? 'text-long' : 'text-short'">
                {{ calcPnl(p).pnlUsd >= 0 ? '+' : '' }}${{ calcPnl(p).pnlUsd.toFixed(2) }}
                <span class="text-xs">({{ calcPnl(p).roePct >= 0 ? '+' : '' }}{{ calcPnl(p).roePct.toFixed(1) }}%)</span>
              </td>
              <td>
                <div class="action-group">
                  <button
                    type="button"
                    class="row-btn"
                    :disabled="busyRow === p.positionPubkey"
                    @click="startEditTpsl(p)"
                    title="Set TP/SL"
                  >
                    <Pencil :size="12" /> TP/SL
                  </button>
                  <button
                    type="button"
                    class="row-btn"
                    :disabled="busyRow === p.positionPubkey"
                    @click="handleClosePosition(p, 0.25)"
                  >
                    25%
                  </button>
                  <button
                    type="button"
                    class="row-btn"
                    :disabled="busyRow === p.positionPubkey"
                    @click="handleClosePosition(p, 0.5)"
                  >
                    50%
                  </button>
                  <button
                    type="button"
                    class="row-btn text-short"
                    :disabled="busyRow === p.positionPubkey"
                    @click="handleClosePosition(p, 1)"
                  >
                    {{ busyRow === p.positionPubkey ? '...' : 'Close' }}
                  </button>
                </div>
              </td>
            </tr>
            <tr v-if="editingPos === p.positionPubkey" class="tpsl-edit-row">
              <td colspan="9">
                <div class="tpsl-inline">
                  <span class="text-muted text-xs">Attach TP / SL ($):</span>
                  <input
                    v-model.number="editTpUsd"
                    type="number"
                    step="0.5"
                    placeholder="Take Profit ($)"
                    class="mini-input mono"
                  />
                  <input
                    v-model.number="editSlUsd"
                    type="number"
                    step="0.5"
                    placeholder="Stop Loss ($)"
                    class="mini-input mono"
                  />
                  <button
                    type="button"
                    class="btn-primary row-btn"
                    :disabled="busyRow === p.positionPubkey"
                    @click="saveTpsl(p)"
                  >
                    Save Orders
                  </button>
                  <button type="button" class="row-btn" @click="editingPos = null">Cancel</button>
                </div>
              </td>
            </tr>
          </template>
        </tbody>
      </table>
    </div>

    <div v-else-if="tab === 'orders'" class="table-scroll">
      <div v-if="limitOrders.length === 0" class="empty-state text-muted">
        No resting limit orders on Janus Vault #{{ activeSession.index }}.
      </div>
      <table v-else class="data-table">
        <thead>
          <tr>
            <th>Asset</th>
            <th>Side</th>
            <th>Size</th>
            <th>Trigger Price</th>
            <th>Type</th>
          </tr>
        </thead>
        <tbody class="mono">
          <tr v-for="(ord, idx) in limitOrders" :key="ord.positionRequestPubkey || idx">
            <td>{{ ord.asset || '--' }}</td>
            <td :class="ord.side === 'long' ? 'text-long' : 'text-short'">{{ ord.side || '--' }}</td>
            <td>${{ Number(ord.sizeUsdDelta || ord.sizeUsd || 0).toFixed(2) }}</td>
            <td>${{ Number(ord.triggerPrice || 0).toFixed(2) }}</td>
            <td>{{ ord.requestChange || 'Limit' }}</td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-else class="table-scroll">
      <div v-if="trades.length === 0" class="empty-state text-muted">
        No completed perpetual trades yet for Janus Vault #{{ activeSession.index }}.
      </div>
      <table v-else class="data-table">
        <thead>
          <tr>
            <th>Action</th>
            <th>Side</th>
            <th>Size</th>
            <th>Price</th>
            <th>Total Fee</th>
            <th>Explorer</th>
          </tr>
        </thead>
        <tbody class="mono">
          <tr v-for="t in trades" :key="t.txHash">
            <td>{{ t.action }}</td>
            <td :class="t.side === 'long' ? 'text-long' : 'text-short'">{{ t.side }}</td>
            <td>${{ Number(t.size || 0).toFixed(2) }}</td>
            <td>${{ Number(t.price || 0).toFixed(2) }}</td>
            <td>${{ Number(t.fee || 0).toFixed(2) }}</td>
            <td>
              <a
                :href="`https://solscan.io/tx/${t.txHash}`"
                target="_blank"
                rel="noopener noreferrer"
                class="text-accent row-inline"
              >
                <span>{{ t.txHash?.slice(0, 8) }}...</span>
                <ArrowUpRight :size="13" />
              </a>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <p v-if="actionMsg" class="text-long dock-msg mono">{{ actionMsg }}</p>
    <p v-if="actionErr" class="text-short dock-msg">{{ actionErr }}</p>
  </section>
</template>

<style scoped>
.dock {
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.dock-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 10px;
}

.dock-right {
  display: flex;
  align-items: center;
  gap: 8px;
}

.refresh-btn,
.close-all-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 11px;
  font-size: var(--text-xs);
}

.row-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  font-size: var(--text-xs);
}

.action-group {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.tpsl-edit-row td {
  background: rgba(255, 255, 255, 0.02);
}

.tpsl-inline {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.mini-input {
  width: 140px;
  padding: 5px 8px;
  font-size: var(--text-xs);
}

.row-inline {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.table-scroll {
  overflow-x: auto;
}

.empty-state {
  padding: 20px 8px;
  font-size: var(--text-sm);
}

.dock-msg {
  margin: 0;
  font-size: var(--text-sm);
}

.spinning {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}
</style>
