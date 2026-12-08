<script setup lang="ts">
/**
 * The pool's internals, for people who want to check them: scan the shielded pool, score
 * the timing gap, generate a Groth16 proof in the browser, relay a pre-built deposit.
 * (Moved here from the Shield modal, which stays simple: PIN, add funds, withdraw.)
 */
import { Sparkles } from 'lucide-vue-next';
import { computed, onMounted, ref } from 'vue';
import { ed25519 } from '@noble/curves/ed25519.js';
import { useJanusApi } from '../composables/useJanusApi';
import {
  RECOMMENDED_SOL_GAS_PROVISION,
  STANDARD_BUCKETS_USDC,
  checkpointStartOffset,
  generateCsprngBlinding,
  planUtxoWithdrawals,
  proveInWorker,
  readStartOffset,
} from '../composables/usePrivacyCash';
import type { PendingPrivacyNote } from '../composables/usePrivacyCashFlow';
import { useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';

const emit = defineEmits<{ (e: 'open-connect'): void }>();
const api = useJanusApi();
const { activeSession } = useSessionKey();
const { rootPubkey, signMessage, signRootTransaction } = useSolanaWallet();

const errorMsg = ref<string | null>(null);
const busy = ref(false);
const selectedBucket = ref<number>(50);
const includeSolGas = ref(true);
const secondsWaited = ref(180);
const postDepositNotes = ref(12);
const telemetry = ref<any>(null);
const shieldResult = ref<any>(null);
const scannedNotesMicro = ref<bigint[]>([]);
const recoveredNotes = ref<PendingPrivacyNote[]>([]);
const restoreStatusMsg = ref<string | null>(null);
const scanStatusMsg = ref<string | null>(null);
const proofStatusMsg = ref<string | null>(null);
const signedDepositB64 = ref('');

onMounted(async () => {
  try {
    telemetry.value = await api.getPrivacyTelemetry();
  } catch {
    // Non-blocking if the backend restarts.
  }
});

const utxoPlanPreview = computed(() =>
  planUtxoWithdrawals(scannedNotesMicro.value, BigInt(selectedBucket.value * 1_000_000)),
);

async function handleScanShieldedPool() {
  errorMsg.value = null;
  scanStatusMsg.value = null;
  restoreStatusMsg.value = null;
  busy.value = true;
  try {
    if (!telemetry.value) {
      telemetry.value = await api.getPrivacyTelemetry();
    }
    const nextIdx = Number(telemetry.value?.trees?.usdc?.next_index ?? 0);
    const startOffset = rootPubkey.value
      ? readStartOffset(rootPubkey.value, 'usdc')
      : Math.max(0, nextIdx - 250);
    const scanStart = Math.min(startOffset, Math.max(0, nextIdx - 250));

    const rangeRes = await api.getPrivacyUtxosRange(scanStart, nextIdx, 'usdc');
    const outputs: string[] = (
      Array.isArray(rangeRes?.encrypted_outputs)
        ? rangeRes.encrypted_outputs
        : Array.isArray(rangeRes)
          ? rangeRes
          : []
    ).filter((x: unknown): x is string => typeof x === 'string' && x.length >= 72);

    if (!rootPubkey.value && !activeSession.value) {
      scannedNotesMicro.value = [];
      recoveredNotes.value = [];
      scanStatusMsg.value = `Scanned [${scanStart}..${nextIdx}] (${outputs.length} pool outputs · connect wallet to decrypt your V2 notes).`;
      await refreshTimingScore();
      return;
    }

    const [{ WasmFactory }, flow] = await Promise.all([
      import('@lightprotocol/hasher.rs'),
      import('../composables/usePrivacyCashFlow'),
    ]);
    const lightWasm = await WasmFactory.getInstance();
    const poseidonHash = (arr: string[]) => lightWasm.poseidonHashString(arr);

    const keyScopes: Array<{ ownerPubkey: string; keys: Awaited<ReturnType<typeof flow.getPrivacyCashKeys>> }> = [];
    if (rootPubkey.value) {
      keyScopes.push({
        ownerPubkey: rootPubkey.value,
        keys: await flow.getPrivacyCashKeys(rootPubkey.value, signMessage),
      });
    }
    if (activeSession.value) {
      const kp = activeSession.value.keypair;
      keyScopes.push({
        ownerPubkey: activeSession.value.pubkey,
        keys: await flow.getPrivacyCashKeys(kp.publicKey.toBase58(), async (msg) =>
          ed25519.sign(msg, kp.secretKey.slice(0, 32)),
        ),
      });
    }

    const decrypted: Array<{
      note: PendingPrivacyNote;
      nullifier0: string;
      nullifier1: string;
    }> = [];
    const seenCommitments = new Set<string>();
    for (const hex of outputs) {
      for (const scope of keyScopes) {
        try {
          const utxo = await flow.decryptUtxoV2(scope.keys.encryptionKeyV2, flow.hexToBytes(hex));
          if (BigInt(utxo.amountMicro || '0') <= 0n) continue;
          const { commitment, nullifier0Pda, nullifier1Pda } = flow.computeUtxoNullifierPdas(
            poseidonHash,
            utxo.amountMicro,
            scope.keys.utxoPubkey,
            utxo.blinding,
            utxo.index,
            scope.keys.utxoPrivKeyV2,
          );
          if (seenCommitments.has(commitment)) continue;
          seenCommitments.add(commitment);
          decrypted.push({
            note: {
              ownerPubkey: scope.ownerPubkey,
              amountMicro: utxo.amountMicro,
              blinding: utxo.blinding,
              index: utxo.index,
              mintAddress: utxo.mintAddress,
              commitment,
              encryptedHex: hex,
              depositSignature: 'recovered-from-pool',
              createdAtUnix: Math.floor(Date.now() / 1000),
            },
            nullifier0: nullifier0Pda.toBase58(),
            nullifier1: nullifier1Pda.toBase58(),
          });
        } catch {
          // Output belongs to another pool participant or scope; ignore cleanly.
        }
      }
    }

    const unspentAmounts: bigint[] = [];
    const unspentNotes: PendingPrivacyNote[] = [];
    if (decrypted.length > 0) {
      const pdas = decrypted.flatMap((d) => [d.nullifier0, d.nullifier1]);
      const spentFlags: boolean[] = [];
      for (let i = 0; i < pdas.length; i += 64) {
        const res = await api.checkPrivacyNullifiers(pdas.slice(i, i + 64));
        spentFlags.push(...(res.spent || []));
      }
      for (let i = 0; i < decrypted.length; i++) {
        const isSpent = Boolean(spentFlags[i * 2]) || Boolean(spentFlags[i * 2 + 1]);
        if (!isSpent) {
          unspentAmounts.push(BigInt(decrypted[i]!.note.amountMicro));
          unspentNotes.push(decrypted[i]!.note);
        }
      }
    }

    if (rootPubkey.value) {
      checkpointStartOffset(rootPubkey.value, 'usdc', nextIdx);
    }
    scannedNotesMicro.value = unspentAmounts;
    recoveredNotes.value = unspentNotes;
    scanStatusMsg.value = `Scanned [${scanStart}..${nextIdx}] (${outputs.length} pool outputs · ${decrypted.length} yours · ${unspentAmounts.length} unspent via batched nullifier RPC check).`;
    await refreshTimingScore();
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleRestoreRecoveredNotes() {
  if (!recoveredNotes.value.length) return;
  errorMsg.value = null;
  restoreStatusMsg.value = null;
  const vk = activeSession.value?.viewingKeyBytes;
  if (!vk) {
    errorMsg.value = 'Unlock your Private Wallet first so restored notes stay encrypted.';
    return;
  }
  busy.value = true;
  try {
    const flow = await import('../composables/usePrivacyCashFlow');
    for (const note of recoveredNotes.value) {
      const scope = activeSession.value && note.ownerPubkey === activeSession.value.pubkey ? 'shield' : 'root';
      await flow.addPendingPrivacyNoteEncrypted(note, vk, scope);
    }
    restoreStatusMsg.value = `Restored ${recoveredNotes.value.length} encrypted note(s) into Add Funds / Cash Out.`;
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
    // Poseidon WASM (~4 MB) loads only when a proof is actually run, never with the page.
    const { WasmFactory } = await import('@lightprotocol/hasher.rs');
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
    emit('open-connect');
    return;
  }
  if (!signedDepositB64.value.trim()) {
    errorMsg.value = 'Paste a base64 deposit transaction to co-sign and relay.';
    return;
  }
  busy.value = true;
  try {
    const signed = await signRootTransaction(signedDepositB64.value.trim());
    const res = await api.relayPrivacyDeposit(true, {
      signedTransaction: signed,
      senderAddress: rootPubkey.value,
    });
    proofStatusMsg.value = `Relayed deposit: ${JSON.stringify(res)}`;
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

</script>

<template>
    <div class="modal-body">
      <div class="jn-well tree-stats" v-if="telemetry">
        <div class="stat-item">
          <span class="text-dim">USDC Pool Size</span>
          <strong class="mono">{{ Number(telemetry.trees?.usdc?.next_index || 0).toLocaleString() }} notes</strong>
        </div>
        <div class="stat-item">
          <span class="text-dim">SOL Pool Size</span>
          <strong class="mono">{{ Number(telemetry.trees?.sol?.next_index || 0).toLocaleString() }} notes</strong>
        </div>
        <div class="stat-item">
          <span class="text-dim">Relayer Fee</span>
          <strong class="mono">0.35% + rent</strong>
        </div>
      </div>

      <div class="jn-field">
        <span>Fixed USDC Privacy Bucket</span>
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
        <span>Include {{ RECOMMENDED_SOL_GAS_PROVISION }} SOL via Privacy Cash relayer for gas & rent</span>
      </label>

      <div class="form-grid">
        <label class="jn-field">
          <span>Notes After Deposit</span>
          <input v-model.number="postDepositNotes" type="number" min="0" class="mono" />
        </label>
        <label class="jn-field">
          <span>Wait Time (sec)</span>
          <input v-model.number="secondsWaited" type="number" min="0" class="mono" />
        </label>
      </div>

      <div class="action-grid">
        <button type="button" class="mini-cta" :disabled="busy" @click="handleScanShieldedPool">
          Scan Pool & Score Shield
        </button>
        <button type="button" class="btn-primary mini-cta" :disabled="busy" @click="handleRunBrowserZkProve">
          <Sparkles :size="14" />
          <span>Generate Groth16 Proof</span>
        </button>
      </div>

      <p v-if="scanStatusMsg" class="text-muted desc mono">{{ scanStatusMsg }}</p>
      <div v-if="recoveredNotes.length" class="jn-well restore-well">
        <span class="text-xs text-muted">Found {{ recoveredNotes.length }} unspent pool note(s) across last 250 outputs.</span>
        <button type="button" class="btn-primary mini-cta" :disabled="busy" @click="handleRestoreRecoveredNotes">
          Restore Found Notes
        </button>
      </div>
      <p v-if="restoreStatusMsg" class="text-long desc mono">{{ restoreStatusMsg }}</p>
      <p v-if="proofStatusMsg" class="text-long desc mono">{{ proofStatusMsg }}</p>

      <div v-if="shieldResult" class="jn-well shield-well">
        <div class="jn-row-between">
          <strong>Timing Shield: {{ shieldResult.shield.tier }} ({{ shieldResult.shield.score_0_to_100 }}/100)</strong>
          <span class="mono text-xs text-muted">
            {{
              scannedNotesMicro.length
                ? `${utxoPlanPreview.steps.length} UTXO step(s)`
                : 'Scan pool first'
            }}
          </span>
        </div>
        <ul v-if="shieldResult.shield.warnings.length" class="warn-list">
          <li v-for="w in shieldResult.shield.warnings" :key="w">{{ w }}</li>
        </ul>
      </div>

      <details class="relay-details">
        <summary class="text-xs text-dim">Relay Root-Signed Deposit</summary>
        <div class="relay-inner">
          <input
            v-model="signedDepositB64"
            type="text"
            class="mono"
            placeholder="Base64 unsigned deposit transaction"
          />
          <button type="button" class="jn-mini-btn" :disabled="busy" @click="handleRelaySignedDeposit">
            Sign & Relay
          </button>
        </div>
      </details>
    </div>

    <p v-if="errorMsg" class="text-short msg-line">{{ errorMsg }}</p>
</template>

<style scoped>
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
  font-size: var(--jn-text-sm);
  line-height: 1.45;
}

.form-grid,
.action-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

.active-well,
.shield-well {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pubkey-line {
  word-break: break-all;
}

.tree-stats {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
  padding: 12px;
}

.stat-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: var(--jn-text-sm);
}

.checkbox-row {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
}

.warn-list {
  margin: 0;
  padding-left: 18px;
  color: var(--jn-short);
  font-size: var(--jn-text-sm);
}

.full-cta,
.mini-cta {
  width: 100%;
  padding: 10px 14px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  font-size: var(--jn-text-sm);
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
  font-size: var(--jn-text-sm);
  word-break: break-word;
}
.restore-well {
  padding: 10px 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.restore-well .mini-cta {
  width: auto;
  flex-shrink: 0;
}

@media (max-width: 540px) {
  .form-grid,
  .tree-stats,
  .action-grid {
    grid-template-columns: 1fr;
  }
}
</style>
