<script setup lang="ts">
import { onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';

const api = useJanusApi();
const { activeSession } = useSessionKey();
const { rootPubkey } = useSolanaWallet();

const auditRoot = ref('');
const auditSession = ref('');
const maxHops = ref(3);
const auditReport = ref<any>(null);
const auditHistory = ref<any[]>([]);
const auditing = ref(false);
const auditError = ref<string | null>(null);

const ofacSyncRes = ref<any>(null);
const syncingOfac = ref(false);

const vkJsonInput = ref('');
const vkVerifyRes = ref<any>(null);
const vkVerifyErr = ref<string | null>(null);

const ALL_SIX_VECTORS = [
  { id: 'direct_sol_transfer', label: 'Direct SOL Transfer' },
  { id: 'shared_private_fee_payer', label: 'Shared Private Fee Payer' },
  { id: 'spl_token_owner_transfer', label: 'SPL Token Owner Transfer' },
  { id: 'ata_creation_rent_funding', label: 'ATA Creation Rent Funding' },
  { id: 'close_account_rent_sweep', label: 'CloseAccount Rent Sweep' },
  { id: 'alt_loaded_account_overlap', label: 'v0/v1 ALT Loaded Account Overlap' },
];

watch(
  [rootPubkey, activeSession],
  ([r, s]) => {
    if (r && !auditRoot.value) auditRoot.value = r;
    if (s && !auditSession.value) auditSession.value = s.pubkey;
  },
  { immediate: true },
);

async function loadHistory() {
  try {
    const res = await api.getAuditHistory();
    auditHistory.value = res.audits || [];
  } catch {
    // Non-blocking.
  }
}

onMounted(() => {
  void loadHistory();
});

async function handleRunAudit() {
  auditError.value = null;
  auditing.value = true;
  try {
    auditReport.value = await api.auditUnlinkability(
      auditRoot.value.trim(),
      auditSession.value.trim(),
      Number(maxHops.value),
    );
    await loadHistory();
  } catch (err) {
    auditError.value = err instanceof Error ? err.message : String(err);
  } finally {
    auditing.value = false;
  }
}

async function handleSyncOfac() {
  syncingOfac.value = true;
  try {
    ofacSyncRes.value = await api.syncOfac();
  } catch (err) {
    auditError.value = err instanceof Error ? err.message : String(err);
  } finally {
    syncingOfac.value = false;
  }
}

async function handleVerifyViewingKey() {
  vkVerifyErr.value = null;
  vkVerifyRes.value = null;
  try {
    const parsed = JSON.parse(vkJsonInput.value);
    vkVerifyRes.value = await api.verifyViewingKeyEnvelope(parsed);
  } catch (err) {
    vkVerifyErr.value = err instanceof Error ? err.message : String(err);
  }
}
</script>

<template>
  <div class="proof-layout">
    <section class="panel section-card" aria-label="6-Vector Linkability Auditor">
      <div class="section-head">
        <div>
          <h1>6-Vector On-Chain Linkability Auditor</h1>
          <p class="text-muted">
            Traverses v0/v1 Solana transactions up to 3 hops to prove zero identity edges between
            your funding wallet and Ghost session.
          </p>
        </div>
        <button type="button" :disabled="syncingOfac" @click="handleSyncOfac">
          {{ syncingOfac ? 'Syncing OFAC...' : 'Sync Live OFAC SDN List' }}
        </button>
      </div>

      <p v-if="ofacSyncRes" class="text-long mono info-line">
        Synced {{ ofacSyncRes.total_addresses }} verified US Treasury OFAC SOL entries ({{ ofacSyncRes.newly_added }} new).
      </p>

      <div class="audit-inputs">
        <label class="field">
          <span>Root Funding Wallet</span>
          <input v-model="auditRoot" type="text" class="mono" placeholder="Root Solana pubkey" />
        </label>
        <label class="field">
          <span>Ephemeral Ghost Wallet</span>
          <input v-model="auditSession" type="text" class="mono" placeholder="Ghost_N pubkey" />
        </label>
        <label class="field hops-field">
          <span>Max Hops</span>
          <input v-model.number="maxHops" type="number" min="1" max="4" class="mono" />
        </label>
        <button type="button" class="btn-primary run-btn" :disabled="auditing" @click="handleRunAudit">
          {{ auditing ? 'Scanning RPC Graph...' : 'Run 6-Vector Forensic Audit' }}
        </button>
      </div>

      <p v-if="auditError" class="text-short info-line">{{ auditError }}</p>

      <div v-if="auditReport" class="report-panel">
        <div class="report-summary">
          <div class="grade-box" :class="auditReport.linked ? 'grade-fail' : 'grade-pass'">
            <span class="text-sm">Forensic Grade</span>
            <strong class="mono grade-val">{{ auditReport.grade }}</strong>
          </div>
          <div class="summary-stats mono">
            <div>Linked: <strong>{{ auditReport.linked ? 'YES' : 'NO' }}</strong></div>
            <div>Hop Distance: <strong>{{ auditReport.hop_distance ?? 'None' }}</strong></div>
            <div>Nodes Scanned: <strong>{{ auditReport.nodes_scanned }}</strong></div>
            <div>V1 Txs Inspected: <strong>{{ auditReport.txs_inspected }}</strong></div>
          </div>
        </div>

        <div class="vector-grid">
          <div
            v-for="v in ALL_SIX_VECTORS"
            :key="v.id"
            class="vector-row"
          >
            <span>{{ v.label }}</span>
            <span
              :class="auditReport.vectors_triggered?.includes(v.id) ? 'status-pill-risk' : 'status-pill-verified'"
            >
              {{ auditReport.vectors_triggered?.includes(v.id) ? 'Leak Detected' : 'Clean' }}
            </span>
          </div>
        </div>

        <div v-if="auditReport.evidence_chain?.length" class="evidence-list">
          <strong>Offending Evidence Chain</strong>
          <div v-for="(edge, idx) in auditReport.evidence_chain" :key="idx" class="evidence-item mono">
            <span>{{ edge.detail }}</span>
            <a
              :href="`https://solscan.io/tx/${edge.signature}`"
              target="_blank"
              rel="noopener noreferrer"
              class="text-brass"
            >
              {{ edge.signature }}
            </a>
          </div>
        </div>
      </div>
    </section>

    <div class="lower-grid">
      <section class="panel section-card" aria-label="Encrypted Viewing Key Verifier">
        <h2>Viewing Key & Pinocchio Commitment</h2>
        <p class="text-muted desc">
          Verify an XChaCha20-Poly1305 encrypted compliance envelope (<code class="mono">janus.viewing_key.v2</code>) and
          inspect its Ed25519 signature and <code class="mono">janus-guard</code> anchor commitment without exposing secrets.
        </p>
        <textarea
          v-model="vkJsonInput"
          rows="5"
          class="vk-textarea mono"
          placeholder="Paste EncryptedViewingEnvelope JSON here..."
        />
        <button type="button" class="btn-primary" @click="handleVerifyViewingKey">
          Verify Ed25519 Attestation
        </button>
        <pre v-if="vkVerifyRes" class="mono verify-out text-long">{{ JSON.stringify(vkVerifyRes, null, 2) }}</pre>
        <p v-if="vkVerifyErr" class="text-short info-line">{{ vkVerifyErr }}</p>
      </section>

      <section class="panel section-card" aria-label="Recent SQLite Audit Log">
        <h2>Recent Forensic Audits (SQLite)</h2>
        <div v-if="auditHistory.length === 0" class="text-muted desc">
          No audits recorded in local telemetry DB yet.
        </div>
        <div v-else class="table-scroll">
          <table class="data-table mono">
            <thead>
              <tr>
                <th>Root</th>
                <th>Ghost</th>
                <th>Linked</th>
                <th>Grade</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in auditHistory" :key="row.id">
                <td>{{ row.root_wallet.slice(0, 6) }}...</td>
                <td>{{ row.session_wallet.slice(0, 6) }}...</td>
                <td :class="row.linked ? 'text-short' : 'text-long'">{{ row.linked ? 'Yes' : 'No' }}</td>
                <td>{{ row.grade }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.proof-layout {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.section-card {
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.section-head {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  flex-wrap: wrap;
  gap: 12px;
}

h1, h2 {
  margin: 0;
  font-size: var(--text-heading);
}

.section-head p, .desc {
  margin: 4px 0 0;
  font-size: var(--text-sm);
  max-width: 65ch;
}

.audit-inputs {
  display: grid;
  grid-template-columns: 1fr 1fr 110px auto;
  gap: 10px;
  align-items: end;
}

.field {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: var(--text-sm);
  color: var(--ink-secondary);
}

.run-btn {
  height: 39px;
  padding: 0 16px;
}

.report-panel {
  background: var(--bg-canvas);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.report-summary {
  display: flex;
  align-items: center;
  gap: 18px;
  flex-wrap: wrap;
}

.grade-box {
  padding: 10px 16px;
  border-radius: var(--radius-sm);
  display: flex;
  flex-direction: column;
  align-items: center;
}

.grade-pass {
  background: var(--signal-long-dim);
  color: var(--signal-long);
}

.grade-fail {
  background: var(--signal-short-dim);
  color: var(--signal-short);
}

.grade-val {
  font-size: 1.5rem;
}

.summary-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 18px;
  font-size: var(--text-sm);
}

.vector-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 8px;
}

.vector-row {
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 8px 10px;
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: var(--text-sm);
}

.evidence-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: var(--text-sm);
}

.evidence-item {
  display: flex;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
}

.lower-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}

.vk-textarea {
  width: 100%;
  background: var(--bg-input);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  color: var(--ink-primary);
  padding: 10px;
  font-size: var(--text-sm);
}

.verify-out {
  background: var(--bg-canvas);
  padding: 10px;
  border-radius: var(--radius-sm);
  font-size: var(--text-sm);
  overflow-x: auto;
  margin: 0;
}

.info-line {
  margin: 0;
  font-size: var(--text-sm);
}

.table-scroll {
  overflow-x: auto;
}

@media (max-width: 900px) {
  .audit-inputs, .lower-grid {
    grid-template-columns: 1fr;
  }
}
</style>
