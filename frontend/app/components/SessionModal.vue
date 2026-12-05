<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import {
  RECOMMENDED_SOL_GAS_PROVISION,
  STANDARD_BUCKETS_USDC,
  planUtxoWithdrawals,
} from '../composables/usePrivacyCash';
import { useSessionKey, validateExitTarget } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void }>();

const api = useJanusApi();
const { activeSession, deriveAndActivate, clearActiveSession } = useSessionKey();
const { rootPubkey, signMessage } = useSolanaWallet();

const tab = ref<'session' | 'shield' | 'exit'>('session');
const sessionIndex = ref(0);
const sessionPin = ref('');
const statusMsg = ref<string | null>(null);
const errorMsg = ref<string | null>(null);
const busy = ref(false);

const selectedBucket = ref<number>(50);
const includeSolGas = ref(true);
const secondsWaited = ref(180);
const postDepositNotes = ref(12);
const telemetry = ref<any>(null);
const shieldResult = ref<any>(null);

const exitRecipient = ref('');
const exitCheckMsg = ref<string | null>(null);

onMounted(async () => {
  try {
    telemetry.value = await api.getPrivacyTelemetry();
  } catch {
    // Non-blocking if backend isn't started yet.
  }
});

const utxoPlanPreview = computed(() => {
  const sampleNotes = [25_000_000n, 25_000_000n];
  return planUtxoWithdrawals(sampleNotes, BigInt(selectedBucket.value * 1_000_000));
});

async function handleDeriveSession() {
  errorMsg.value = null;
  statusMsg.value = null;
  if (!rootPubkey.value) {
    errorMsg.value = 'Connect your root Solana wallet in the top bar first.';
    return;
  }
  busy.value = true;
  try {
    // Pre-screen root wallet against real OFAC SDN SOL list before provisioning.
    await api.screenWallet(rootPubkey.value);
    const sess = await deriveAndActivate({
      signMessage,
      sessionPin: sessionPin.value,
      sessionIndex: Number(sessionIndex.value),
    });
    statusMsg.value = `Session #${sess.index} derived in browser memory: ${sess.pubkey}`;
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function refreshTimingScore() {
  errorMsg.value = null;
  try {
    const usdcNext = Number(telemetry.value?.trees?.usdc?.next_index ?? 109_758);
    shieldResult.value = await api.scoreTimingShield({
      asset: 'usdc',
      deposit_next_index: Math.max(0, usdcNext - Number(postDepositNotes.value)),
      current_next_index: usdcNext,
      seconds_waited: Number(secondsWaited.value),
      bucket_usdc_micro: Number(selectedBucket.value) * 1_000_000,
      allow_custom: false,
    });
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  }
}

async function handleVerifyExitTarget() {
  errorMsg.value = null;
  exitCheckMsg.value = null;
  if (!rootPubkey.value) {
    errorMsg.value = 'Connect your root wallet to verify it cannot receive direct exits.';
    return;
  }
  try {
    validateExitTarget(rootPubkey.value, exitRecipient.value);
    await api.checkExitPolicy(rootPubkey.value, exitRecipient.value);
    exitCheckMsg.value = 'Verified safe exit address (disjoint from root wallet cluster).';
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  }
}
</script>

<template>
  <div v-if="props.open" class="modal-backdrop" @click.self="emit('close')">
    <section
      class="modal-card panel"
      role="dialog"
      aria-modal="true"
      aria-label="Incognito Session Manager"
    >
      <div class="modal-header">
        <h2>Incognito Session & Privacy Shield</h2>
        <button type="button" class="close-btn" @click="emit('close')">Close</button>
      </div>

      <div class="segmented modal-tabs">
        <button type="button" :class="{ active: tab === 'session' }" @click="tab = 'session'">
          1. Session Key (2FA)
        </button>
        <button type="button" :class="{ active: tab === 'shield' }" @click="tab = 'shield'">
          2. Shield & Timing
        </button>
        <button type="button" :class="{ active: tab === 'exit' }" @click="tab = 'exit'">
          3. Private Exit
        </button>
      </div>

      <div v-if="tab === 'session'" class="modal-body">
        <p class="text-muted desc">
          Your ephemeral trading wallet is derived locally from BOTH a domain-bound wallet signature
          and your Session PIN (PBKDF2 + HKDF). Zero keys leave your browser, and clearing storage
          recovers open positions cleanly.
        </p>

        <div class="form-grid">
          <label class="field">
            <span>Session Index</span>
            <input v-model.number="sessionIndex" type="number" min="0" max="99" class="mono" />
          </label>
          <label class="field">
            <span>2FA Session PIN (min 6 chars)</span>
            <input
              v-model="sessionPin"
              type="password"
              placeholder="Required for recovery"
              autocomplete="off"
            />
          </label>
        </div>

        <div v-if="activeSession" class="active-box">
          <div class="row-between">
            <span class="text-muted">Active Ghost Wallet (#{{ activeSession.index }})</span>
            <button type="button" @click="clearActiveSession">Lock Session</button>
          </div>
          <div class="mono text-long pubkey-line">{{ activeSession.pubkey }}</div>
        </div>

        <button type="button" class="btn-primary full-cta" :disabled="busy" @click="handleDeriveSession">
          {{ busy ? 'Screening & Deriving...' : 'Derive / Recover Session Wallet' }}
        </button>
      </div>

      <div v-if="tab === 'shield'" class="modal-body">
        <div class="tree-stats" v-if="telemetry">
          <div class="stat-item">
            <span class="text-dim">Privacy Cash USDC Pool</span>
            <strong class="mono">{{ Number(telemetry.trees?.usdc?.next_index || 0).toLocaleString() }} notes</strong>
          </div>
          <div class="stat-item">
            <span class="text-dim">Privacy Cash SOL Pool</span>
            <strong class="mono">{{ Number(telemetry.trees?.sol?.next_index || 0).toLocaleString() }} notes</strong>
          </div>
          <div class="stat-item">
            <span class="text-dim">Relayer Withdraw Fee</span>
            <strong class="mono">0.35% + rent</strong>
          </div>
        </div>

        <div class="field">
          <span>Fixed USDC Privacy Bucket (prevents exact-amount linking)</span>
          <div class="segmented">
            <button
              v-for="b in STANDARD_BUCKETS_USDC"
              :key="b"
              type="button"
              :class="{ active: selectedBucket === b }"
              @click="selectedBucket = b"
            >
              ${{ b }}
            </button>
          </div>
        </div>

        <label class="checkbox-row">
          <input v-model="includeSolGas" type="checkbox" />
          <span>Bundle {{ RECOMMENDED_SOL_GAS_PROVISION }} SOL via Privacy Cash relayer for gas & rent (prevents 1-hop root funding link)</span>
        </label>

        <div class="form-grid">
          <label class="field">
            <span>New Pool Notes Since Deposit</span>
            <input v-model.number="postDepositNotes" type="number" min="0" class="mono" />
          </label>
          <label class="field">
            <span>Stealth Wait (seconds)</span>
            <input v-model.number="secondsWaited" type="number" min="0" class="mono" />
          </label>
        </div>

        <button type="button" class="full-cta" @click="refreshTimingScore">
          Evaluate Timing Shield & UTXO Plan
        </button>

        <div v-if="shieldResult" class="shield-box">
          <div class="row-between">
            <strong>Timing Shield: {{ shieldResult.shield.tier }} ({{ shieldResult.shield.score_0_to_100 }}/100)</strong>
            <span class="mono text-sm">Split into {{ utxoPlanPreview.steps.length }} UTXO step(s)</span>
          </div>
          <ul v-if="shieldResult.shield.warnings.length" class="warn-list">
            <li v-for="w in shieldResult.shield.warnings" :key="w">{{ w }}</li>
          </ul>
        </div>
      </div>

      <div v-if="tab === 'exit'" class="modal-body">
        <p class="text-muted desc">
          Never sweep Ghost session profits or close ATA rent directly back to your funding wallet.
          Re-shield through Privacy Cash or specify a fresh unlinked Solana address.
        </p>
        <label class="field">
          <span>Destination Exit Wallet</span>
          <input
            v-model="exitRecipient"
            type="text"
            class="mono"
            placeholder="Fresh Solana public key"
          />
        </label>
        <button type="button" class="btn-primary full-cta" @click="handleVerifyExitTarget">
          Verify Unlinked Exit Target
        </button>
        <p v-if="exitCheckMsg" class="text-long msg-line">{{ exitCheckMsg }}</p>
      </div>

      <p v-if="statusMsg" class="text-long msg-line">{{ statusMsg }}</p>
      <p v-if="errorMsg" class="text-short msg-line">{{ errorMsg }}</p>
    </section>
  </div>
</template>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  background: rgba(9, 11, 14, 0.78);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
  z-index: 60;
}

.modal-card {
  width: 100%;
  max-width: 560px;
  padding: 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.modal-header h2 {
  margin: 0;
  font-size: var(--text-heading);
}

.close-btn {
  padding: 6px 10px;
  font-size: var(--text-sm);
}

.modal-tabs {
  width: 100%;
}

.modal-tabs > button {
  flex: 1;
}

.modal-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.desc {
  margin: 0;
  font-size: var(--text-sm);
  line-height: 1.45;
}

.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.active-box, .shield-box {
  background: var(--bg-input);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.row-between {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.pubkey-line {
  font-size: var(--text-sm);
  word-break: break-all;
}

.tree-stats {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
}

.stat-item {
  background: var(--bg-input);
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: var(--text-sm);
}

.checkbox-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.warn-list {
  margin: 0;
  padding-left: 18px;
  color: var(--accent-brass);
  font-size: var(--text-sm);
}

.full-cta {
  width: 100%;
  padding: 10px 14px;
}

.msg-line {
  margin: 0;
  font-size: var(--text-sm);
  word-break: break-word;
}

@media (max-width: 560px) {
  .form-grid, .tree-stats {
    grid-template-columns: 1fr;
  }
}
</style>
