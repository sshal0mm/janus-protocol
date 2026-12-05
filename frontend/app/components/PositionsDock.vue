<script setup lang="ts">
import { ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { useSessionKey } from '../composables/useSessionKey';
import { signBase64TxWithKeypair } from '../composables/useSolanaWallet';

const props = defineProps<{ refreshKey: number }>();

const api = useJanusApi();
const { activeSession } = useSessionKey();

const tab = ref<'positions' | 'orders' | 'history'>('positions');
const positions = ref<any[]>([]);
const trades = ref<any[]>([]);
const loading = ref(false);
const actionMsg = ref<string | null>(null);
const actionErr = ref<string | null>(null);

async function refreshAll() {
  if (!activeSession.value) {
    positions.value = [];
    trades.value = [];
    return;
  }
  loading.value = true;
  try {
    const [posRes, trRes] = await Promise.all([
      api.getPerpsPositions(activeSession.value.pubkey),
      api.getPerpsTrades(activeSession.value.pubkey),
    ]);
    positions.value = Array.isArray(posRes?.dataList) ? posRes.dataList : [];
    trades.value = Array.isArray(trRes?.dataList) ? trRes.dataList : [];
  } catch {
    // Keep last state cleanly.
  } finally {
    loading.value = false;
  }
}

watch([activeSession, () => props.refreshKey], () => {
  void refreshAll();
}, { immediate: true });

async function handleClosePosition(pos: any) {
  if (!activeSession.value) return;
  actionMsg.value = null;
  actionErr.value = null;
  try {
    const built = await api.buildPerpsDecrease({
      positionPubkey: pos.positionPubkey,
      receiveToken: pos.collateralToken || 'USDC',
      entirePosition: true,
      maxSlippageBps: '100',
    });
    const signed = signBase64TxWithKeypair(built.serializedTxBase64, activeSession.value.keypair, false);
    const res = await api.executePerpsTx('decrease', signed);
    actionMsg.value = `Closed position cleanly: ${res.txid}`;
    await refreshAll();
  } catch (err) {
    actionErr.value = err instanceof Error ? err.message : String(err);
  }
}
</script>

<template>
  <section class="dock panel" aria-label="Session Positions and History">
    <div class="dock-header">
      <div class="segmented">
        <button type="button" :class="{ active: tab === 'positions' }" @click="tab = 'positions'">
          Positions ({{ positions.length }})
        </button>
        <button type="button" :class="{ active: tab === 'history' }" @click="tab = 'history'">
          Trades ({{ trades.length }})
        </button>
      </div>

      <div class="dock-right">
        <NuxtLink to="/proof" class="status-pill-verified" v-if="activeSession">
          Verify 0 Links
        </NuxtLink>
        <button type="button" @click="refreshAll" :disabled="loading || !activeSession">
          {{ loading ? 'Syncing...' : 'Refresh' }}
        </button>
      </div>
    </div>

    <div v-if="!activeSession" class="empty-state text-muted">
      Derive or recover an Incognito Session to inspect live isolated Jupiter Perps positions.
    </div>

    <div v-else-if="tab === 'positions'" class="table-scroll">
      <div v-if="positions.length === 0" class="empty-state text-muted">
        No open Jupiter Perps positions on Session #{{ activeSession.index }}.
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
            <th>Fees (Open/Borrow)</th>
            <th>Net PnL</th>
            <th>Action</th>
          </tr>
        </thead>
        <tbody class="mono">
          <tr v-for="p in positions" :key="p.positionPubkey">
            <td>{{ p.asset }}</td>
            <td :class="p.side === 'long' ? 'text-long' : 'text-short'">{{ p.side }} {{ p.leverage }}x</td>
            <td>${{ Number(p.sizeUsd || 0).toFixed(2) }}</td>
            <td>${{ Number(p.entryPriceUsd || 0).toFixed(2) }}</td>
            <td>${{ Number(p.markPriceUsd || 0).toFixed(2) }}</td>
            <td class="text-brass">${{ Number(p.liquidationPriceUsd || 0).toFixed(2) }}</td>
            <td>${{ (Number(p.openFeesUsd || 0) + Number(p.borrowFeesUsd || 0)).toFixed(2) }}</td>
            <td :class="Number(p.pnlAfterFeesUsd || 0) >= 0 ? 'text-long' : 'text-short'">
              ${{ Number(p.pnlAfterFeesUsd || 0).toFixed(2) }}
            </td>
            <td>
              <button type="button" @click="handleClosePosition(p)">Close</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-else class="table-scroll">
      <div v-if="trades.length === 0" class="empty-state text-muted">
        No completed perpetual trades yet for this session.
      </div>
      <table v-else class="data-table">
        <thead>
          <tr>
            <th>Action</th>
            <th>Side</th>
            <th>Size</th>
            <th>Price</th>
            <th>Total Fee</th>
            <th>Tx</th>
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
                class="text-brass"
              >
                {{ t.txHash?.slice(0, 8) }}...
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
  padding: 12px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.dock-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.dock-right {
  display: flex;
  align-items: center;
  gap: 8px;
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
</style>
