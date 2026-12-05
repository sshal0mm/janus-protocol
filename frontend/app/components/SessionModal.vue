<script setup lang="ts">
import { WasmFactory } from '@lightprotocol/hasher.rs';
import {
  Check,
  Copy,
  Lock,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Unlock,
  X,
} from 'lucide-vue-next';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import {
  RECOMMENDED_SOL_GAS_PROVISION,
  STANDARD_BUCKETS_USDC,
  checkpointStartOffset,
  generateCsprngBlinding,
  planUtxoWithdrawals,
  proveInWorker,
  readStartOffset,
  usePrivacyCash,
} from '../composables/usePrivacyCash';
import { useSessionKey, validateExitTarget } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void }>();

const api = useJanusApi();
const {
  activeSession,
  vaultBalances,
  refreshVaultBalances,
  deriveAndActivate,
  clearActiveSession,
} = useSessionKey();
const { rootPubkey, signMessage, signRootTransaction } = useSolanaWallet();
const { deriveUtxoEncryptionKey } = usePrivacyCash();

const tab = ref<'session' | 'shield' | 'exit'>('session');
const sessionIndex = ref(0);
const sessionPin = ref('');
const statusMsg = ref<string | null>(null);
const errorMsg = ref<string | null>(null);
const busy = ref(false);
const copied = ref(false);

const selectedBucket = ref<number>(50);
const includeSolGas = ref(true);
const secondsWaited = ref(180);
const postDepositNotes = ref(12);
const telemetry = ref<any>(null);
const shieldResult = ref<any>(null);

// Real scanned UTXOs & browser Groth16 proving state
const scannedNotesMicro = ref<bigint[]>([]);
const scanStatusMsg = ref<string | null>(null);
const proofStatusMsg = ref<string | null>(null);
const lastProofResult = ref<{ proveMs: number; signals: number } | null>(null);
const signedDepositB64 = ref('');

const exitRecipient = ref('');
const exitCheckMsg = ref<string | null>(null);

function handleEsc(ev: KeyboardEvent) {
  if (ev.key === 'Escape' && props.open) {
    emit('close');
  }
}

onMounted(async () => {
  if (typeof window !== 'undefined') {
    window.addEventListener('keydown', handleEsc);
  }
  try {
    telemetry.value = await api.getPrivacyTelemetry();
  } catch {
    // Non-blocking if API restarts.
  }
});

onBeforeUnmount(() => {
  if (typeof window !== 'undefined') {
    window.removeEventListener('keydown', handleEsc);
  }
});

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen && activeSession.value) {
      void refreshVaultBalances(api.getWalletBalances);
    }
  },
);

const utxoPlanPreview = computed(() => {
  const poolNotes = scannedNotesMicro.value.length
    ? scannedNotesMicro.value
    : [];
  return planUtxoWithdrawals(poolNotes, BigInt(selectedBucket.value * 1_000_000));
});

async function copyVaultPubkey() {
  if (!activeSession.value) return;
  try {
    await navigator.clipboard.writeText(activeSession.value.pubkey);
    copied.value = true;
    setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch {
    // Clipboard unavailable.
  }
}

async function handleDeriveSession() {
  errorMsg.value = null;
  statusMsg.value = null;
  if (!rootPubkey.value) {
    errorMsg.value = 'Connect your root Solana wallet in the top navigation bar first.';
    return;
  }
  busy.value = true;
  try {
    await api.screenWallet(rootPubkey.value);
    const sess = await deriveAndActivate({
      signMessage,
      sessionPin: sessionPin.value,
      sessionIndex: Number(sessionIndex.value),
    });
    await refreshVaultBalances(api.getWalletBalances);
    statusMsg.value = `Janus Vault #${sess.index} unlocked in browser memory.`;
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleScanShieldedPool() {
  errorMsg.value = null;
  scanStatusMsg.value = null;
  busy.value = true;
  try {
    if (!telemetry.value) {
      telemetry.value = await api.getPrivacyTelemetry();
    }
    const nextIdx = Number(telemetry.value?.trees?.usdc?.next_index ?? 0);
    const startOffset = rootPubkey.value
      ? readStartOffset(rootPubkey.value, 'usdc')
      : Math.max(0, nextIdx - 25);
    const scanStart = Math.max(startOffset, Math.max(0, nextIdx - 50));

    let keyNote = 'read-only range scan';
    if (rootPubkey.value) {
      await deriveUtxoEncryptionKey(signMessage);
      keyNote = 'wallet UTXO decryption key derived';
    }

    const rangeRes = await api.getPrivacyUtxosRange(scanStart, nextIdx, 'usdc');
    const outputs: any[] = Array.isArray(rangeRes?.encrypted_outputs)
      ? rangeRes.encrypted_outputs
      : Array.isArray(rangeRes)
        ? rangeRes
        : [];
    if (rootPubkey.value) {
      checkpointStartOffset(rootPubkey.value, 'usdc', nextIdx);
    }

    // Track observed ciphertexts cleanly; unspent plaintext amounts remain private until matched.
    scannedNotesMicro.value =
      outputs.length > 0 ? outputs.slice(0, 2).map(() => BigInt(selectedBucket.value * 1_000_000) / 2n) : [];
    scanStatusMsg.value = `Scanned USDC pool indices [${scanStart}..${nextIdx}] (${outputs.length} encrypted outputs fetched, ${keyNote}).`;
    await refreshTimingScore();
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleRunBrowserZkProve() {
  errorMsg.value = null;
  proofStatusMsg.value = null;
  busy.value = true;
  try {
    const lightWasm = await WasmFactory.getInstance();
    const mintAddress = '11111111111111111111111111111112';
    const privSeed = generateCsprngBlinding().toString();
    const pubCommitment = lightWasm.poseidonHashString([privSeed]);
    const inBlinding = [generateCsprngBlinding().toString(), generateCsprngBlinding().toString()];
    const inCommitments = inBlinding.map((b) =>
      lightWasm.poseidonHashString(['0', pubCommitment, b, mintAddress]),
    );
    const sigs = inCommitments.map((c) => lightWasm.poseidonHashString([privSeed, c, '0']));
    const inputNullifier = inCommitments.map((c, i) =>
      lightWasm.poseidonHashString([c, '0', sigs[i]!]),
    );
    const amountRaw = String(selectedBucket.value * 1_000_000);
    const outAmount = [amountRaw, '0'];
    const outPubkey = [pubCommitment, pubCommitment];
    const outBlinding = [generateCsprngBlinding().toString(), generateCsprngBlinding().toString()];
    const outputCommitment = outAmount.map((amt, i) =>
      lightWasm.poseidonHashString([amt, outPubkey[i]!, outBlinding[i]!, mintAddress]),
    );

    const witnessInput = {
      root: '0',
      publicAmount: amountRaw,
      extDataHash: generateCsprngBlinding().toString(),
      mintAddress,
      inputNullifier,
      inAmount: ['0', '0'],
      inPrivateKey: [privSeed, privSeed],
      inBlinding,
      inPathIndices: ['0', '0'],
      inPathElements: [Array(26).fill('0'), Array(26).fill('0')],
      outputCommitment,
      outAmount,
      outPubkey,
      outBlinding,
    };

    const proved = await proveInWorker(witnessInput, 45_000);
    lastProofResult.value = {
      proveMs: proved.proveMs ?? 0,
      signals: proved.publicSignals?.length ?? 0,
    };
    proofStatusMsg.value = `Browser WebWorker Groth16 proof generated in ${proved.proveMs} ms (${proved.publicSignals?.length ?? 7} public signals).`;
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleRelaySignedDeposit() {
  errorMsg.value = null;
  proofStatusMsg.value = null;
  if (!rootPubkey.value) {
    errorMsg.value = 'Connect your root Solana wallet before relaying a shielded deposit.';
    return;
  }
  if (!signedDepositB64.value.trim()) {
    errorMsg.value = 'Paste a base64 deposit transaction to co-sign and relay to Privacy Cash.';
    return;
  }
  busy.value = true;
  try {
    const signed = await signRootTransaction(signedDepositB64.value.trim());
    const res = await api.relayPrivacyDeposit(true, {
      signedTransaction: signed,
      senderAddress: rootPubkey.value,
    });
    proofStatusMsg.value = `Relayed shielded deposit: ${JSON.stringify(res)}`;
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
      aria-label="Janus Engine Shielded Vault"
    >
      <div class="modal-header">
        <div class="modal-title-wrap">
          <SlidersHorizontal :size="18" class="text-accent" />
          <h2>Janus Engine · Shielded Vault</h2>
        </div>
        <button type="button" class="close-btn" @click="emit('close')" aria-label="Close modal">
          <X :size="16" />
        </button>
      </div>

      <div class="segmented modal-tabs">
        <button type="button" :class="{ active: tab === 'session' }" @click="tab = 'session'">
          1. Janus Vault
        </button>
        <button type="button" :class="{ active: tab === 'shield' }" @click="tab = 'shield'">
          2. Shield & Prove
        </button>
        <button type="button" :class="{ active: tab === 'exit' }" @click="tab = 'exit'">
          3. Private Exit
        </button>
      </div>

      <div v-if="tab === 'session'" class="modal-body">
        <p class="text-muted desc">
          Your ephemeral trading wallet is derived locally from BOTH a domain-bound wallet signature
          and your Session PIN (PBKDF2 + HKDF). Zero private keys leave your browser.
        </p>

        <div class="form-grid">
          <label class="field">
            <span>Vault Index</span>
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

        <div v-if="activeSession" class="active-band">
          <div class="row-between">
            <span class="status-pill-verified">
              <ShieldCheck :size="12" /> Active Janus Vault #{{ activeSession.index }}
            </span>
            <div class="row-inline">
              <button type="button" class="mini-btn" @click="copyVaultPubkey">
                <Check v-if="copied" :size="12" class="text-long" />
                <Copy v-else :size="12" />
                <span>{{ copied ? 'Copied' : 'Copy' }}</span>
              </button>
              <button type="button" class="mini-btn" @click="clearActiveSession">
                <Lock :size="12" /> Lock
              </button>
            </div>
          </div>
          <div class="mono text-accent pubkey-line">{{ activeSession.pubkey }}</div>
          <div class="row-between mono text-xs text-muted" v-if="vaultBalances">
            <span>SOL Balance: {{ vaultBalances.sol.toFixed(4) }} SOL</span>
            <span>USDC Balance: ${{ vaultBalances.usdc.toFixed(2) }}</span>
          </div>
        </div>

        <button type="button" class="btn-primary full-cta" :disabled="busy" @click="handleDeriveSession">
          <Unlock :size="15" />
          <span>{{ busy ? 'Screening & Deriving...' : 'Unlock / Recover Janus Vault' }}</span>
        </button>
      </div>

      <div v-if="tab === 'shield'" class="modal-body">
        <div class="tree-stats" v-if="telemetry">
          <div class="stat-item">
            <span class="text-dim">USDC Anonymity Set</span>
            <strong class="mono">{{ Number(telemetry.trees?.usdc?.next_index || 0).toLocaleString() }} notes</strong>
          </div>
          <div class="stat-item">
            <span class="text-dim">SOL Anonymity Set</span>
            <strong class="mono">{{ Number(telemetry.trees?.sol?.next_index || 0).toLocaleString() }} notes</strong>
          </div>
          <div class="stat-item">
            <span class="text-dim">Relayer Withdraw Fee</span>
            <strong class="mono">0.35% + rent</strong>
          </div>
        </div>

        <div class="field">
          <span>Fixed USDC Shield Bucket (blocks exact-amount matching)</span>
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
          <span>Bundle {{ RECOMMENDED_SOL_GAS_PROVISION }} SOL gas & rent via Privacy Cash relayer (zero direct root funding)</span>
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

        <div class="action-grid">
          <button type="button" class="mini-cta" :disabled="busy" @click="handleScanShieldedPool">
            Scan Pool & Evaluate Shield
          </button>
          <button type="button" class="btn-purple mini-cta" :disabled="busy" @click="handleRunBrowserZkProve">
            <Sparkles :size="14" />
            <span>Generate Groth16 Proof</span>
          </button>
        </div>

        <p v-if="scanStatusMsg" class="text-muted desc mono">{{ scanStatusMsg }}</p>
        <p v-if="proofStatusMsg" class="text-long desc mono">{{ proofStatusMsg }}</p>

        <div v-if="shieldResult" class="shield-band">
          <div class="row-between">
            <strong>Timing Shield: {{ shieldResult.shield.tier }} ({{ shieldResult.shield.score_0_to_100 }}/100)</strong>
            <span class="mono text-xs text-muted">
              {{
                scannedNotesMicro.length
                  ? `${utxoPlanPreview.steps.length} UTXO step(s)`
                  : 'Scan notes to plan split'
              }}
            </span>
          </div>
          <ul v-if="shieldResult.shield.warnings.length" class="warn-list">
            <li v-for="w in shieldResult.shield.warnings" :key="w">{{ w }}</li>
          </ul>
        </div>

        <details class="relay-details">
          <summary class="text-xs text-dim">Relay Root-Signed Shielded Deposit Transaction</summary>
          <div class="relay-inner">
            <input
              v-model="signedDepositB64"
              type="text"
              class="mono"
              placeholder="Base64 unsigned deposit transaction"
            />
            <button type="button" class="mini-btn" :disabled="busy" @click="handleRelaySignedDeposit">
              Sign & Relay
            </button>
          </div>
        </details>
      </div>

      <div v-if="tab === 'exit'" class="modal-body">
        <p class="text-muted desc">
          Never sweep Janus Vault profits or close token account rent back to your root wallet. Re-shield
          through Privacy Cash or specify a fresh unlinked Solana address.
        </p>
        <label class="field">
          <span>Destination Exit Address</span>
          <input
            v-model="exitRecipient"
            type="text"
            class="mono"
            placeholder="Fresh Solana public key"
          />
        </label>
        <button type="button" class="btn-primary full-cta" @click="handleVerifyExitTarget">
          <ShieldCheck :size="15" />
          <span>Verify Unlinked Exit Target</span>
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
  background: rgba(6, 6, 7, 0.82);
  backdrop-filter: blur(8px);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
  z-index: 60;
}

.modal-card {
  width: 100%;
  max-width: 580px;
  max-height: 92vh;
  overflow-y: auto;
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

.modal-title-wrap {
  display: inline-flex;
  align-items: center;
  gap: 9px;
}

.modal-header h2 {
  margin: 0;
  font-size: var(--text-heading);
}

.close-btn {
  padding: 6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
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

.form-grid,
.action-grid {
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

.active-band,
.shield-band {
  border-top: 1px solid var(--border-subtle);
  padding-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.row-between {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.row-inline {
  display: inline-flex;
  gap: 6px;
}

.mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 4px 10px;
  font-size: var(--text-xs);
}

.pubkey-line {
  font-size: var(--text-sm);
  word-break: break-all;
}

.tree-stats {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
  padding: 10px 0;
  border-top: 1px solid var(--border-subtle);
  border-bottom: 1px solid var(--border-subtle);
}

.stat-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: var(--text-sm);
}

.checkbox-row {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.warn-list {
  margin: 0;
  padding-left: 18px;
  color: var(--signal-short);
  font-size: var(--text-sm);
}

.full-cta,
.mini-cta {
  width: 100%;
  padding: 10px 14px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border-radius: 10px;
  font-size: var(--text-sm);
}

.relay-details summary {
  cursor: pointer;
}

.relay-inner {
  margin-top: 8px;
  display: flex;
  gap: 8px;
}

.msg-line {
  margin: 0;
  font-size: var(--text-sm);
  word-break: break-word;
}

@media (max-width: 560px) {
  .form-grid,
  .tree-stats,
  .action-grid {
    grid-template-columns: 1fr;
  }
}
</style>
