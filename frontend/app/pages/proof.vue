<script setup lang="ts">
import {
  Check,
  Copy,
  Download,
  FileKey2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-vue-next';
import { onMounted, ref, watch } from 'vue';
import { useJanusApi } from '../composables/useJanusApi';
import { buildAndSignViewingEnvelope, useSessionKey } from '../composables/useSessionKey';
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
const vkCopied = ref(false);
const telemetryRootHex = ref('0a'.repeat(32));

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
    const [histRes, telRes] = await Promise.all([
      api.getAuditHistory(),
      api.getPrivacyTelemetry().catch(() => null),
    ]);
    auditHistory.value = histRes.audits || [];
    const rootHex = telRes?.trees?.usdc?.root;
    if (typeof rootHex === 'string' && rootHex.length >= 16) {
      telemetryRootHex.value = rootHex;
    }
  } catch {
    // Non-blocking on initial render.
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

async function handleGenerateViewingEnvelope() {
  vkVerifyErr.value = null;
  vkVerifyRes.value = null;
  if (!activeSession.value) {
    vkVerifyErr.value = 'Unlock a Janus Vault first to generate a client-side Viewing Key envelope.';
    return;
  }
  try {
    const envelope = await buildAndSignViewingEnvelope({
      vault: activeSession.value,
      rootWallet: rootPubkey.value || activeSession.value.pubkey,
      exitRecipient: activeSession.value.pubkey,
      venue: 'jupiter_perps',
      depositedUsdcMicro: 50_000_000,
      realizedPnlUsdcMicro: 0,
      feesPaidUsdcMicro: 30_000,
      netExitUsdcMicro: 49_970_000,
      associationSetRootHex: telemetryRootHex.value,
      txSignatures: [],
    });
    vkJsonInput.value = JSON.stringify(envelope, null, 2);
  } catch (err) {
    vkVerifyErr.value = err instanceof Error ? err.message : String(err);
  }
}

async function copyEnvelopeJson() {
  if (!vkJsonInput.value.trim()) return;
  try {
    await navigator.clipboard.writeText(vkJsonInput.value);
    vkCopied.value = true;
    setTimeout(() => {
      vkCopied.value = false;
    }, 1500);
  } catch {
    // Clipboard unavailable.
  }
}

function downloadEnvelopeJson() {
  if (!vkJsonInput.value.trim()) return;
  const blob = new Blob([vkJsonInput.value], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `janus-viewing-envelope-${Date.now()}.json`;
  a.click();
  URL.revokeObjectURL(url);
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
    <section class="panel section-card" aria-label="Privacy Isolation Architecture">
      <div class="section-head">
        <div>
          <h1>6-Vector Privacy Isolation & Audit</h1>
          <p class="text-muted">
            Verifies v0/v1 Solana transactions up to 4 hops to confirm zero on-chain edges between
            your funding wallet and active Janus Vault.
          </p>
        </div>
        <button type="button" class="sync-btn" :disabled="syncingOfac" @click="handleSyncOfac">
          <RefreshCw :size="14" :class="{ spinning: syncingOfac }" />
          <span>{{ syncingOfac ? 'Syncing OFAC...' : 'Sync OFAC SDN List' }}</span>
        </button>
      </div>

      <p v-if="ofacSyncRes" class="text-long mono info-line">
        Synced {{ ofacSyncRes.total_addresses }} verified US Treasury OFAC SOL entries ({{ ofacSyncRes.newly_added }} new).
      </p>

      <!-- Interactive SVG Privacy Isolation Graph -->
      <div class="graph-shell" aria-label="Janus Privacy Isolation Diagram">
        <svg viewBox="0 0 820 128" class="isolation-svg" role="img">
          <defs>
            <linearGradient id="barrierGrad" x1="0" y1="0" x2="1" y2="0">
              <stop offset="0%" stop-color="#A63EFF" />
              <stop offset="100%" stop-color="#16FF93" />
            </linearGradient>
          </defs>

          <!-- Root Wallet Node -->
          <rect x="14" y="24" width="210" height="80" rx="14" fill="#111116" stroke="rgba(255,255,255,0.14)" />
          <text x="32" y="54" fill="#A3A3AB" font-size="11" font-family="Geist, sans-serif">ROOT WALLET (PUBLIC)</text>
          <text x="32" y="80" fill="#F4F4F6" font-size="13" font-family="Geist Mono, monospace">
            {{ auditRoot ? `${auditRoot.slice(0, 6)}...${auditRoot.slice(-4)}` : 'Connect Root' }}
          </text>

          <!-- Connection / ZK Shield Line -->
          <line
            x1="224"
            y1="64"
            x2="305"
            y2="64"
            :stroke="auditReport?.linked ? '#FB7185' : 'url(#barrierGrad)'"
            stroke-width="2"
            stroke-dasharray="5 5"
          />

          <!-- Privacy Cash Pool Node -->
          <rect
            x="305"
            y="18"
            width="210"
            height="92"
            rx="14"
            fill="#14141B"
            :stroke="auditReport?.linked ? '#FB7185' : '#16FF93'"
            stroke-width="1.5"
          />
          <text x="323" y="47" fill="#16FF93" font-size="11" font-weight="600" font-family="Geist, sans-serif">
            PRIVACY CASH ZK POOL
          </text>
          <text x="323" y="70" fill="#F4F4F6" font-size="12" font-family="Geist Mono, monospace">
            Groth16 BN254 JoinSplit
          </text>
          <text x="323" y="92" :fill="auditReport?.linked ? '#FB7185' : '#A3A3AB'" font-size="11" font-family="Geist Mono, monospace">
            {{
              auditReport
                ? auditReport.linked
                  ? `ALERT: ${auditReport.vectors_triggered?.length || 1} LEAK EDGE`
                  : '0 IDENTITY EDGES VERIFIED'
                : 'AWAITING GRAPH SCAN'
            }}
          </text>

          <!-- Outbound Shielded Edge -->
          <line
            x1="515"
            y1="64"
            x2="596"
            y2="64"
            :stroke="auditReport?.linked ? '#FB7185' : '#16FF93'"
            stroke-width="2"
          />

          <!-- Janus Vault Node -->
          <rect x="596" y="24" width="210" height="80" rx="14" fill="#111116" stroke="rgba(22,255,147,0.35)" />
          <text x="614" y="54" fill="#A63EFF" font-size="11" font-weight="600" font-family="Geist, sans-serif">
            JANUS VAULT (2FA EPHEMERAL)
          </text>
          <text x="614" y="80" fill="#F4F4F6" font-size="13" font-family="Geist Mono, monospace">
            {{ auditSession ? `${auditSession.slice(0, 6)}...${auditSession.slice(-4)}` : 'Unlock Vault' }}
          </text>
        </svg>
      </div>

      <div class="audit-inputs">
        <label class="field">
          <span>Root Funding Wallet</span>
          <input v-model="auditRoot" type="text" class="mono" placeholder="Root Solana pubkey" />
        </label>
        <label class="field">
          <span>Ephemeral Janus Vault</span>
          <input v-model="auditSession" type="text" class="mono" placeholder="Janus Vault pubkey" />
        </label>
        <label class="field hops-field">
          <span>Max Hops</span>
          <input v-model.number="maxHops" type="number" min="1" max="4" class="mono" />
        </label>
        <button type="button" class="btn-primary run-btn" :disabled="auditing" @click="handleRunAudit">
          <ShieldCheck :size="15" />
          <span>{{ auditing ? 'Scanning Graph...' : 'Run Forensic Audit' }}</span>
        </button>
      </div>

      <p v-if="auditError" class="text-short info-line">{{ auditError }}</p>

      <div v-if="auditReport" class="report-band">
        <div class="report-summary">
          <div class="grade-box" :class="auditReport.linked ? 'grade-fail' : 'grade-pass'">
            <span class="text-xs">Forensic Grade</span>
            <strong class="mono grade-val">{{ auditReport.grade }}</strong>
          </div>
          <div class="summary-stats mono">
            <div>Linked: <strong>{{ auditReport.linked ? 'YES' : 'NO' }}</strong></div>
            <div>Hop Distance: <strong>{{ auditReport.hop_distance ?? 'None' }}</strong></div>
            <div>Nodes Scanned: <strong>{{ auditReport.nodes_scanned }}</strong></div>
            <div>Txs Inspected: <strong>{{ auditReport.txs_inspected }}</strong></div>
          </div>
        </div>

        <div class="vector-grid">
          <div v-for="v in ALL_SIX_VECTORS" :key="v.id" class="vector-row">
            <span>{{ v.label }}</span>
            <span :class="auditReport.vectors_triggered?.includes(v.id) ? 'status-pill-risk' : 'status-pill-verified'">
              <ShieldAlert v-if="auditReport.vectors_triggered?.includes(v.id)" :size="12" />
              <ShieldCheck v-else :size="12" />
              {{ auditReport.vectors_triggered?.includes(v.id) ? 'Leak Detected' : 'Clean' }}
            </span>
          </div>
        </div>

        <div v-if="auditReport.evidence_chain?.length" class="evidence-list">
          <strong>Evidence Chain</strong>
          <div v-for="(edge, idx) in auditReport.evidence_chain" :key="idx" class="evidence-item mono">
            <span>{{ edge.detail }}</span>
            <a
              :href="`https://solscan.io/tx/${edge.signature}`"
              target="_blank"
              rel="noopener noreferrer"
              class="text-accent"
            >
              {{ edge.signature }}
            </a>
          </div>
        </div>
      </div>
    </section>

    <div class="lower-grid">
      <section class="panel section-card" aria-label="Encrypted Viewing Key Exporter and Verifier">
        <div class="section-head">
          <div>
            <h2>Viewing Key Envelope & Attestation</h2>
            <p class="text-muted desc">
              Encrypt selective audit data with <code class="mono">XChaCha20-Poly1305</code>, sign the
              commitment via <code class="mono">Ed25519</code> for <code class="mono">janus-guard</code>,
              and verify without revealing root identity.
            </p>
          </div>
        </div>

        <div class="vk-toolbar">
          <button type="button" class="btn-purple mini-btn" @click="handleGenerateViewingEnvelope">
            <FileKey2 :size="14" />
            <span>Generate Encrypted Envelope</span>
          </button>
          <button type="button" class="mini-btn" :disabled="!vkJsonInput" @click="copyEnvelopeJson">
            <Check v-if="vkCopied" :size="13" class="text-long" />
            <Copy v-else :size="13" />
            <span>{{ vkCopied ? 'Copied' : 'Copy JSON' }}</span>
          </button>
          <button type="button" class="mini-btn" :disabled="!vkJsonInput" @click="downloadEnvelopeJson">
            <Download :size="13" />
            <span>Download</span>
          </button>
        </div>

        <textarea
          v-model="vkJsonInput"
          rows="5"
          class="vk-textarea mono"
          placeholder="Click 'Generate Encrypted Envelope' or paste EncryptedViewingEnvelope JSON..."
        />
        <button type="button" class="btn-primary" @click="handleVerifyViewingKey">
          Verify Ed25519 Attestation
        </button>
        <pre v-if="vkVerifyRes" class="mono verify-out text-long">{{ JSON.stringify(vkVerifyRes, null, 2) }}</pre>
        <p v-if="vkVerifyErr" class="text-short info-line">{{ vkVerifyErr }}</p>
      </section>

      <section class="panel section-card" aria-label="Local Audit History">
        <h2>Local Audit History</h2>
        <p class="text-muted desc">
          Root identities are one-way SHA-256 committed locally so historical logs never store
          plaintext root addresses alongside Janus Vaults.
        </p>
        <div v-if="auditHistory.length === 0" class="text-muted desc">
          No audits recorded yet.
        </div>
        <div v-else class="table-scroll">
          <table class="data-table mono">
            <thead>
              <tr>
                <th>Root Commitment</th>
                <th>Janus Vault</th>
                <th>Linked</th>
                <th>Grade</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in auditHistory" :key="row.id">
                <td>{{ row.root_commitment }}</td>
                <td>{{ row.session_wallet.slice(0, 6) }}...{{ row.session_wallet.slice(-4) }}</td>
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
  gap: 14px;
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

h1,
h2 {
  margin: 0;
  font-size: var(--text-heading);
}

.section-head p,
.desc {
  margin: 4px 0 0;
  font-size: var(--text-sm);
  max-width: 66ch;
}

.sync-btn,
.mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 12px;
  font-size: var(--text-xs);
}

.graph-shell {
  width: 100%;
  overflow-x: auto;
  border-top: 1px solid var(--border-subtle);
  border-bottom: 1px solid var(--border-subtle);
  padding: 8px 0;
}

.isolation-svg {
  width: 100%;
  height: auto;
  display: block;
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
  display: inline-flex;
  align-items: center;
  gap: 7px;
}

.report-band {
  border-top: 1px solid var(--border-subtle);
  padding-top: 14px;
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
  padding: 10px 18px;
  border-radius: 12px;
  display: flex;
  flex-direction: column;
  align-items: center;
}

.grade-pass {
  background: var(--signal-long-dim);
  color: var(--signal-long);
}

.grade-fail {
  background: rgba(190, 18, 60, 0.24);
  color: #FDA4AF;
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
  border-bottom: 1px solid rgba(255, 255, 255, 0.05);
  padding: 8px 4px;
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
  gap: 14px;
}

.vk-toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.vk-textarea {
  font-size: var(--text-xs);
}

.verify-out {
  background: rgba(6, 6, 7, 0.7);
  padding: 10px;
  border-radius: 10px;
  font-size: var(--text-xs);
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

@media (max-width: 900px) {
  .audit-inputs,
  .lower-grid {
    grid-template-columns: 1fr;
  }
}
</style>
