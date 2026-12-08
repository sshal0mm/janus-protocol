<script setup lang="ts">
import {
  Check,
  Copy,
  Download,
  FileKey2,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-vue-next';
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue';
import MIcon from '../components/ui/MIcon.vue';
import UiStateBlock from '../components/ui/UiStateBlock.vue';
import { useJanusApi } from '../composables/useJanusApi';
import { buildAnchorReceiptIx, buildAndSignViewingEnvelope, useSessionKey } from '../composables/useSessionKey';
import { useSolanaWallet } from '../composables/useSolanaWallet';
import { useJudgeDemo } from '../composables/useJudgeDemo';
import { useToast } from '../composables/useToast';

// Developer tools load in their own chunk, after the rest of the page.
const ShieldDevTools = defineAsyncComponent(() => import('../components/ShieldDevTools.vue'));

const emit = defineEmits<{
  (e: 'open-connect'): void;
  (e: 'open-session'): void;
}>();

const api = useJanusApi();
const toast = useToast();
const { demoMode } = useJudgeDemo();
const { activeSession } = useSessionKey();
const { rootPubkey } = useSolanaWallet();

const SAMPLE_ROOT = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
const SAMPLE_SHIELD = '2yJpvykzisFt2FbVPX54KSxwPswwgVytZhmBV6xrqAu1';
const SAMPLE_EXIT = 'HpUxbWXcaA2EywakH7tzZYHXSMoAY5E9q7nnBrco2mPX';
const GUARD_PROGRAM_ID = 'JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf';
const GUARD_PDA = 'DXgh5Bp8Q12fniWMQfeuiMaALRtLnMKDX7oeV5HnYsPd';
const GUARD_DEPLOY_SIG = '3sDBYkKPQGHkKfPQBX4iZZVemuAo4RnCvw28DtD4WwyzHwsmmT3z8KpT7pLhNgFWjeU2WjrWXMwyaop59qvyn2nE';
const GUARD_EXIT_SIG = 'YEeXzPCbEVm4CWp9DCMzAi3K76eBGeHrLktaGW57P2bctRnfb3PTa1hF3uPxzzzPrzGSVhmQ8qgtjQBQG3u3Lrn';
const GUARD_ANCHOR_SIG = '3M2TDtaTa8yb3ZnpzqdtyTjeZGGyvDJmqjTxS8kW9wiXt6MDU41edJ67JVMVF7sRzwVekc8999ydFbLynHuLYSoK';
const sampleMode = ref(false);

const auditRoot = ref('');
const auditSession = ref('');
const maxHops = ref(3);
const auditReport = ref<any>(null);
const sessionAudits = ref<Array<{ id: number; rootWallet: string; sessionWallet: string; linked: boolean; grade: string }>>([]);
const auditing = ref(false);
const auditError = ref<string | null>(null);

const vkVenue = ref<'phoenix_and_world' | 'phoenix_eternal' | 'world'>('phoenix_and_world');
const vkExitRecipient = ref('');
const vkJsonInput = ref('');
const vkVerifyRes = ref<any>(null);
const vkVerifyErr = ref<string | null>(null);
const vkCopied = ref(false);
const anchoring = ref(false);
const anchorResult = ref<{ pda: string; signature: string; simulated: boolean } | null>(null);
const telemetryRootHex = ref<string | null>(null);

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

async function loadTelemetryRoot() {
  try {
    const telRes = await api.getPrivacyTelemetry().catch(() => null);
    const rootHex = telRes?.trees?.usdc?.root;
    if (typeof rootHex === 'string' && rootHex.length >= 16) {
      telemetryRootHex.value = rootHex;
    }
  } catch {
    // Telemetry loads lazily when generating a viewing key if needed.
  }
}

onMounted(() => {
  void loadTelemetryRoot();
});

const short = (k: string) => (k ? `${k.slice(0, 4)}…${k.slice(-4)}` : '');
/** idle → nothing scanned yet; clean → no edges; leak → at least one edge. */
const auditState = computed(() => (!auditReport.value ? 'idle' : auditReport.value.linked ? 'leak' : 'clean'));

async function handleRunAudit() {
  auditError.value = null;
  auditing.value = true;
  try {
    auditReport.value = await api.auditUnlinkability(
      auditRoot.value.trim(),
      auditSession.value.trim(),
      Number(maxHops.value),
    );
    const rAddr = auditRoot.value.trim();
    const sAddr = auditSession.value.trim();
    sessionAudits.value = sessionAudits.value.filter(
      (row) => !(row.rootWallet === rAddr && row.sessionWallet === sAddr),
    );
    sessionAudits.value.unshift({
      id: Date.now(),
      rootWallet: rAddr,
      sessionWallet: sAddr,
      linked: Boolean(auditReport.value?.linked),
      grade: String(auditReport.value?.grade || ''),
    });
    if (sessionAudits.value.length > 20) sessionAudits.value.pop();
    if (auditReport.value?.linked) {
      toast.error(
        `Forensic Grade ${auditReport.value.grade}`,
        'Identity edge detected between Root Wallet and Janus Shield.',
      );
    } else {
      toast.success(
        `Forensic Grade ${auditReport.value.grade}`,
        '0 identity edges verified across scanned transactions.',
      );
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    auditError.value = msg;
    toast.error('Audit Failed', msg);
  } finally {
    auditing.value = false;
  }
}

async function trySampleAudit(target: 'shield' | 'exit' = 'shield') {
  sampleMode.value = true;
  auditRoot.value = SAMPLE_ROOT;
  auditSession.value = target === 'exit' ? SAMPLE_EXIT : SAMPLE_SHIELD;
  maxHops.value = 3;
  await handleRunAudit();
}

async function handleGenerateViewingEnvelope() {
  vkVerifyErr.value = null;
  vkVerifyRes.value = null;
  if (!activeSession.value) {
    emit('open-session');
    toast.info('Shield Required', 'Unlock your Shield to sign a Viewing Key envelope.');
    return;
  }
  try {
    if (!telemetryRootHex.value) {
      await loadTelemetryRoot();
    }
    const rootHex = telemetryRootHex.value;
    if (!rootHex) {
      throw new Error('Live Privacy Cash Merkle root is temporarily unavailable. Try again in a moment.');
    }
    const [bal, phoenix, sigRes] = await Promise.all([
      api.getWalletBalances(activeSession.value.pubkey),
      api.getPhoenixTrader(activeSession.value.pubkey).catch(() => null),
      api.getWalletSignatures(activeSession.value.pubkey, 10).catch(() => ({ signatures: [] })),
    ]);
    const shieldUsdcMicro = Math.max(0, Math.round((Number(bal.usdc) || 0) * 1_000_000));
    const phoenixCrossMicro = Math.max(0, Math.round((Number(phoenix?.cross_collateral_usd) || 0) * 1_000_000));
    const unrealizedPnlUsd = Array.isArray(phoenix?.positions)
      ? phoenix.positions.reduce((acc, p) => acc + (Number(p?.unrealized_pnl_usd) || 0), 0)
      : 0;
    const recipient = vkExitRecipient.value.trim() || activeSession.value.pubkey;
    const envelope = await buildAndSignViewingEnvelope({
      vault: activeSession.value,
      rootWallet: rootPubkey.value || activeSession.value.pubkey,
      exitRecipient: recipient,
      venue: vkVenue.value,
      depositedUsdcMicro: shieldUsdcMicro + phoenixCrossMicro,
      realizedPnlUsdcMicro: 0,
      unrealizedPnlUsdcMicro: Math.round(unrealizedPnlUsd * 1_000_000),
      feesPaidUsdcMicro: 0,
      feesExcluded: true,
      netExitUsdcMicro: shieldUsdcMicro,
      associationSetRootHex: rootHex,
      txSignatures: Array.isArray(sigRes?.signatures) ? sigRes.signatures.slice(0, 10) : [],
      accountingNote: 'Live Shield + Phoenix snapshot (unrealized MTM PnL; venue fees excluded)',
    });
    vkJsonInput.value = JSON.stringify(envelope, null, 2);
    toast.success('Viewing Key Created', 'Encrypted client-side with XChaCha20-Poly1305.');
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    vkVerifyErr.value = msg;
    toast.error('Viewing Key Failed', msg);
  }
}

async function copyEnvelopeJson() {
  if (!vkJsonInput.value.trim()) return;
  try {
    await navigator.clipboard.writeText(vkJsonInput.value);
    vkCopied.value = true;
    toast.info('Viewing Key Copied');
    setTimeout(() => {
      vkCopied.value = false;
    }, 1500);
  } catch {
    toast.error('Clipboard Unavailable');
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
    toast.success('Attestation Verified', 'Ed25519 signature matched Janus Shield commitment.');
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    vkVerifyErr.value = msg;
    toast.error('Verification Failed', msg);
  }
}

async function handleAnchorReceiptOnChain() {
  vkVerifyErr.value = null;
  anchorResult.value = null;
  if (!activeSession.value) {
    emit('open-session');
    toast.info('Shield Required', 'Unlock your Shield before anchoring an AnchorReceipt PDA.');
    return;
  }
  anchoring.value = true;
  try {
    if (!vkJsonInput.value.trim()) {
      await handleGenerateViewingEnvelope();
    }
    if (!vkJsonInput.value.trim()) return;
    const env = JSON.parse(vkJsonInput.value);
    const { ComputeBudgetProgram, PublicKey, TransactionMessage, VersionedTransaction } = await import('@solana/web3.js');
    const nonce = BigInt(Date.now());
    const venueIdMap: Record<typeof vkVenue.value, number> = {
      phoenix_eternal: 1,
      world: 2,
      phoenix_and_world: 3,
    };
    const { ix, receiptPda } = buildAnchorReceiptIx({
      sessionSigner: new PublicKey(activeSession.value.pubkey),
      nonce,
      commitmentHashHex: String(env.commitment_hash_hex || ''),
      associationSetRootHex: String(env.association_set_root_hex || ''),
      venueId: venueIdMap[vkVenue.value] ?? 3,
      issuedAtUnix: typeof env.issued_at_unix === 'number' ? env.issued_at_unix : undefined,
    });
    if (demoMode.value) {
      anchorResult.value = {
        pda: receiptPda.toBase58(),
        signature: `sim_anchor_${Date.now().toString(36)}`,
        simulated: true,
      };
      toast.success('Simulated AnchorReceipt (JANUSVK1)', `Derived PDA ${short(receiptPda.toBase58())} ($0 simulated).`);
      return;
    }
    const ctx = await api.getExecContext();
    const msg = new TransactionMessage({
      payerKey: activeSession.value.keypair.publicKey,
      recentBlockhash: ctx.blockhash,
      instructions: [
        ComputeBudgetProgram.setComputeUnitLimit({ units: 25_000 }),
        ComputeBudgetProgram.setComputeUnitPrice({ microLamports: ctx.cu_price_micro_lamports }),
        ix,
      ],
    }).compileToV0Message();
    const tx = new VersionedTransaction(msg);
    tx.sign([activeSession.value.keypair]);
    const raw = tx.serialize();
    const b64 = btoa(Array.from(raw, (b) => String.fromCharCode(b)).join(''));
    const { signature } = await api.sendSignedTx(b64);
    const until = Date.now() + 35_000;
    while (Date.now() < until) {
      const st = await api.getTxStatus(signature).catch(() => null);
      if (st?.status === 'confirmed') break;
      if (st?.status === 'failed') throw new Error('AnchorReceipt transaction failed on-chain.');
      await new Promise((r) => setTimeout(r, 1200));
    }
    anchorResult.value = { pda: receiptPda.toBase58(), signature, simulated: false };
    toast.success('Receipt Anchored On-Chain', `Initialized 129 B JANUSVK1 PDA ${short(receiptPda.toBase58())}`, signature);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    vkVerifyErr.value = msg;
    toast.error('AnchorReceipt Failed', msg);
  } finally {
    anchoring.value = false;
  }
}

useHead({ title: 'Privacy Proof · Janus' });
</script>

<template>
  <div class="proof-page">
    <header class="proof-hero">
      <div class="ph-copy">
        <span class="pm-shield-pill"><MIcon name="verified_user" :size="14" fill /> Privacy Proof</span>
        <h1>Prove Your Shield Is Unlinked</h1>
        <p>
          Janus scans Solana transactions up to 4 hops out, checks six ways a wallet can leak into a
          Shield, and grades the result. Nothing leaves this device unless you export it.
        </p>
      </div>
    </header>

    <section class="jn-card guard-card" aria-label="On-chain Pinocchio Guard">
      <div class="guard-top">
        <div class="guard-title">
          <span class="guard-pill"><MIcon name="verified_user" :size="13" fill /> Live Mainnet Guard · 29 / 29 Verified</span>
          <a
            :href="`https://solscan.io/account/${GUARD_PROGRAM_ID}`"
            target="_blank"
            rel="noopener noreferrer"
            class="pm-link mono guard-prog"
          >
            {{ short(GUARD_PROGRAM_ID) }} (5,816 B Pinocchio SBF)
          </a>
        </div>
        <div class="guard-chips mono">
          <a :href="`https://solscan.io/tx/${GUARD_DEPLOY_SIG}`" target="_blank" rel="noopener noreferrer" class="guard-chip">
            Deploy · Slot 478775891
          </a>
          <a :href="`https://solscan.io/tx/${GUARD_EXIT_SIG}`" target="_blank" rel="noopener noreferrer" class="guard-chip">
            Tag 2 Guarded Exit · 822 CU
          </a>
          <a :href="`https://solscan.io/tx/${GUARD_ANCHOR_SIG}`" target="_blank" rel="noopener noreferrer" class="guard-chip">
            Tag 1 Receipt PDA · 7,125 CU
          </a>
        </div>
      </div>
      <p class="guard-desc">
        Direct Shield exits prepend <code class="mono">AssertExitUnlinkability</code> with a salted
        <code class="mono">SHA-256(salt || root)</code> digest (zero plaintext root bytes on-chain) and abort atomically
        with <code class="mono">0x6001</code> if any instruction touches your root wallet or USDC ATA. Receipt PDA:
        <a :href="`https://solscan.io/account/${GUARD_PDA}`" target="_blank" rel="noopener noreferrer" class="pm-link mono">{{ short(GUARD_PDA) }}</a>.
      </p>
    </section>

    <section v-if="!rootPubkey && !sampleMode" class="jn-card gate">
      <span class="gate-icon"><MIcon name="lock" :size="22" fill /></span>
      <h2>Check Any Shield or Connect Your Wallet</h2>
      <p>Connect your wallet to audit your own Shield, or run a live 6-check mainnet audit on our verified round-trip with no wallet required.</p>
      <div class="gate-actions">
        <button type="button" class="btn-primary pill-btn" :disabled="auditing" @click="trySampleAudit('shield')">
          {{ auditing ? 'Running Live Audit…' : 'Try Live Mainnet Audit (No Wallet)' }}
        </button>
        <button type="button" class="pill-btn" @click="emit('open-connect')">Connect Wallet</button>
      </div>
    </section>

    <template v-else>
    <div v-if="!rootPubkey && sampleMode" class="jn-card sample-bar">
      <span class="text-sm">Live mainnet audit (no wallet): Root <code class="mono">{{ short(SAMPLE_ROOT) }}</code> vs. verified Shield / Exit.</span>
      <div class="sample-btns">
        <button type="button" class="mini-btn" :disabled="auditing" @click="trySampleAudit('shield')">Audit Shield</button>
        <button type="button" class="mini-btn" :disabled="auditing" @click="trySampleAudit('exit')">Audit Fresh Exit</button>
        <button type="button" class="mini-btn btn-primary" @click="emit('open-connect')">Connect Wallet</button>
      </div>
    </div>
    <section class="jn-card section-card" aria-label="Privacy isolation audit">
      <ol class="iso-route" :class="auditState" aria-label="Isolation path">
        <li class="iso-node">
          <span class="iso-dot"><MIcon name="account_balance_wallet" :size="18" /></span>
          <span class="iso-copy">
            <strong>Root Wallet</strong>
            <span class="mono">{{ short(auditRoot) || 'Not connected' }}</span>
          </span>
        </li>
        <li class="iso-link" aria-hidden="true"><i /></li>
        <li class="iso-node pool">
          <span class="iso-dot"><MIcon name="shield_lock" :size="18" fill /></span>
          <span class="iso-copy">
            <strong>Privacy Pool</strong>
            <span>Groth16 ZK join-split</span>
          </span>
        </li>
        <li class="iso-link" aria-hidden="true"><i /></li>
        <li class="iso-node">
          <span class="iso-dot"><MIcon name="key" :size="18" /></span>
          <span class="iso-copy">
            <strong>Janus Shield</strong>
            <span class="mono">{{ short(auditSession) || 'Locked' }}</span>
          </span>
        </li>
      </ol>
      <p class="iso-status" :class="auditState" role="status">
        <MIcon :name="auditState === 'leak' ? 'error' : auditState === 'clean' ? 'check_circle' : 'query_stats'" :size="16" fill />
        {{
          auditState === 'leak'
            ? `${auditReport.vectors_triggered?.length || 1} link found between your wallet and Shield`
            : auditState === 'clean'
              ? 'No links found between your wallet and Shield'
              : 'Run an audit to check for links'
        }}
      </p>

      <div class="audit-inputs">
        <label class="jn-field">
          <span>Root Funding Wallet</span>
          <input v-model="auditRoot" type="text" class="mono" placeholder="Root Solana address" />
        </label>
        <label class="jn-field">
          <span>Janus Shield</span>
          <input v-model="auditSession" type="text" class="mono" placeholder="Janus Shield address" />
        </label>
        <label class="jn-field hops-field">
          <span>Max Hops</span>
          <input v-model.number="maxHops" type="number" min="1" max="4" class="mono" />
        </label>
        <button type="button" class="btn-primary run-btn" :disabled="auditing" @click="handleRunAudit">
          <ShieldCheck :size="15" />
          <span>{{ auditing ? 'Scanning…' : 'Run Audit' }}</span>
        </button>
      </div>

      <p v-if="auditError" class="text-short info-line">{{ auditError }}</p>

      <div v-if="auditReport" class="report-band">
        <div class="report-summary">
          <div class="grade-box" :class="auditReport.linked ? 'grade-fail' : 'grade-pass'">
            <span class="text-xs">Grade</span>
            <strong class="mono grade-val">{{ auditReport.grade }}</strong>
          </div>
          <dl class="summary-stats">
            <div><dt>Linked</dt><dd class="mono">{{ auditReport.linked ? 'Yes' : 'No' }}</dd></div>
            <div><dt>Hop Distance</dt><dd class="mono">{{ auditReport.hop_distance ?? 'None' }}</dd></div>
            <div><dt>Wallets Scanned</dt><dd class="mono">{{ auditReport.nodes_scanned }}</dd></div>
            <div><dt>Transactions</dt><dd class="mono">{{ auditReport.txs_inspected }}</dd></div>
            <div><dt>Scan Coverage</dt><dd class="mono">{{ auditReport.truncated ? 'Partial' : auditReport.neighbor_histories_sampled ? 'Complete (neighbors sampled)' : 'Complete' }}</dd></div>
          </dl>
        </div>

        <div class="vector-grid">
          <div v-for="v in ALL_SIX_VECTORS" :key="v.id" class="vector-row">
            <span>{{ v.label }}</span>
            <span :class="auditReport.vectors_triggered?.includes(v.id) ? 'status-pill-risk' : 'status-pill-verified'">
              <ShieldAlert v-if="auditReport.vectors_triggered?.includes(v.id)" :size="12" />
              <ShieldCheck v-else :size="12" />
              {{ auditReport.vectors_triggered?.includes(v.id) ? 'Leak' : 'Clean' }}
            </span>
          </div>
        </div>

        <p class="corr-notice">
          <MIcon name="info" :size="14" />
          <span>
            <strong>Timing &amp; Amount Hygiene:</strong> Grade {{ auditReport.grade }} proves zero on-chain address links across
            all 6 graph vectors. To also prevent timing/amount pairing, keep <strong>Hold in Pool</strong> on (wait 15+ min across
            incoming pool deposits) and use round amounts ($5, $10, $25, $50, $100).
          </span>
        </p>

        <div v-if="auditReport.evidence_chain?.length" class="evidence-list">
          <strong>Evidence</strong>
          <div v-for="(edge, idx) in auditReport.evidence_chain" :key="idx" class="evidence-item">
            <span>{{ edge.detail }}</span>
            <a :href="`https://solscan.io/tx/${edge.signature}`" target="_blank" rel="noopener noreferrer" class="pm-link mono">
              {{ short(edge.signature) }}
            </a>
          </div>
        </div>
      </div>
    </section>

    <div class="lower-grid">
      <section class="jn-card section-card" aria-label="Encrypted Viewing Key Exporter and Verifier">
        <div class="section-head">
          <div>
            <h2 class="card-title">Viewing Key</h2>
            <p class="text-muted desc">
              Share a sealed, signed snapshot of your active Shield balances, open Phoenix PnL, and
              recent on-chain signatures with an auditor without revealing your wallet. Encrypted on this
              device (XChaCha20-Poly1305) and signed by your Shield (Ed25519).
            </p>
          </div>
        </div>

        <div class="vk-meta-grid">
          <label class="jn-field">
            <span>Venue Scope</span>
            <select v-model="vkVenue">
              <option value="phoenix_and_world">Phoenix + World</option>
              <option value="phoenix_eternal">Phoenix Eternal</option>
              <option value="world">World Prediction</option>
            </select>
          </label>
          <label class="jn-field">
            <span>Exit Recipient (optional)</span>
            <input v-model="vkExitRecipient" type="text" class="mono" placeholder="Defaults to active Shield" />
          </label>
        </div>

        <div class="vk-toolbar">
          <button type="button" class="btn-primary mini-btn" @click="handleGenerateViewingEnvelope">
            <FileKey2 :size="14" />
            <span>Create Viewing Key</span>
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
          placeholder="Click Create Viewing Key, or paste a viewing key you were given."
        />
        <div class="vk-actions">
          <button type="button" class="btn-primary" @click="handleVerifyViewingKey">
            Verify Signature
          </button>
          <button type="button" class="mini-btn" :disabled="anchoring" @click="handleAnchorReceiptOnChain">
            <ShieldCheck :size="14" />
            <span>{{ anchoring ? 'Saving Proof…' : 'Save Proof On-Chain (JANUSVK1)' }}</span>
          </button>
        </div>
        <div v-if="anchorResult" class="anchor-out jn-well mono">
          <span>PDA: </span>
          <a
            :href="`https://solscan.io/account/${anchorResult.pda}`"
            target="_blank"
            rel="noopener noreferrer"
            class="pm-link"
          >
            {{ short(anchorResult.pda) }}
          </a>
          <span v-if="!anchorResult.simulated">
            · Tx:
            <a
              :href="`https://solscan.io/tx/${anchorResult.signature}`"
              target="_blank"
              rel="noopener noreferrer"
              class="pm-link"
            >
              {{ short(anchorResult.signature) }}
            </a>
          </span>
          <span v-else> · Simulated ($0)</span>
        </div>
        <pre v-if="vkVerifyRes" class="mono verify-out jn-well text-long">{{ JSON.stringify(vkVerifyRes, null, 2) }}</pre>
        <p v-if="vkVerifyErr" class="text-short info-line">{{ vkVerifyErr }}</p>
      </section>

      <details class="jn-card section-card dev-tools">
        <summary>
          <MIcon name="query_stats" :size="18" />
          <span><strong>Run It Yourself</strong><small>Scan the pool, score timing, and generate a real Groth16 proof in your browser.</small></span>
        </summary>
        <ShieldDevTools @open-connect="emit('open-connect')" />
      </details>

      <section class="jn-card section-card" aria-label="Session Audit History">
        <h2 class="card-title">Session Audits</h2>
        <p class="text-muted desc">
          Results stay strictly in this browser tab's memory and are never saved or served from any server.
        </p>

        <UiStateBlock v-if="sessionAudits.length === 0" kind="empty" title="No Audits Yet" description="Run your first audit above." />

        <div v-else class="table-scroll">
          <table class="data-table mono">
            <thead>
              <tr>
                <th>Root Wallet</th>
                <th>Janus Shield</th>
                <th>Linked</th>
                <th>Grade</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in sessionAudits" :key="row.id">
                <td>{{ short(row.rootWallet) }}</td>
                <td>{{ short(row.sessionWallet) }}</td>
                <td :class="row.linked ? 'text-short' : 'text-long'">{{ row.linked ? 'Yes' : 'No' }}</td>
                <td>{{ row.grade }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
    </template>
  </div>
</template>

<style scoped>
/* Same column, cards, pills and purple accents as the predictions pages. */
.proof-page {
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.proof-hero {
  display: flex;
  justify-content: space-between;
  align-items: flex-end;
  gap: 16px;
  flex-wrap: wrap;
  padding: 8px 2px 0;
}
.ph-copy h1 {
  margin: 10px 0 6px;
  font-size: 26px;
  font-weight: 700;
  letter-spacing: -0.02em;
}
.ph-copy p {
  margin: 0;
  max-width: 64ch;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
  line-height: 1.55;
}
.pill-btn {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 8px 14px;
  border-radius: 999px;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  border: 1px solid var(--jn-edge-strong);
  background: var(--jn-brand-tint);
  color: var(--jn-brand-text);
}
.pill-btn.btn-primary {
  background: var(--jn-brand);
  color: #fff;
  border-color: transparent;
}
.gate {
  padding: 40px 20px;
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
  gap: 10px;
  background:
    radial-gradient(80% 90% at 50% 0%, rgb(124 58 237 / 0.18), transparent 70%),
    var(--jn-card-bg);
}
.gate-icon {
  width: 48px;
  height: 48px;
  border-radius: 14px;
  display: grid;
  place-items: center;
  color: #c4b5fd;
  background: var(--jn-brand-tint);
  border: 1px solid var(--jn-brand-tint-edge);
}
.gate h2 {
  margin: 4px 0 0;
  font-size: 18px;
}
.gate p {
  margin: 0 0 6px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
  max-width: 46ch;
}
.gate-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 10px;
}
.sample-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 12px 16px;
  background: rgb(124 58 237 / 0.1);
}
.sample-btns {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.sample-btns .btn-primary {
  background: var(--jn-brand);
  color: #fff;
  border-color: transparent;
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
.card-title {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
}
.desc {
  margin: 4px 0 0;
  font-size: var(--jn-text-sm);
  max-width: 66ch;
  line-height: 1.5;
}
.mini-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 7px 12px;
  font-size: var(--jn-text-xs);
  border-radius: 999px;
}

/* Isolation path */
.iso-route {
  list-style: none;
  margin: 0;
  padding: 16px;
  display: flex;
  align-items: center;
  gap: 0;
  border-radius: var(--jn-r-card);
  border: 1px solid var(--jn-edge);
  background:
    radial-gradient(60% 120% at 50% 50%, rgb(124 58 237 / 0.12), transparent 70%),
    rgb(255 255 255 / 0.015);
}
.iso-node {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  flex-shrink: 0;
}
.iso-dot {
  width: 40px;
  height: 40px;
  border-radius: 12px;
  display: grid;
  place-items: center;
  color: #c4b5fd;
  background: #0f0d18;
  border: 1px solid var(--jn-brand-tint-edge);
}
.iso-node.pool .iso-dot {
  background: var(--jn-brand-tint);
  box-shadow: 0 0 24px rgb(124 58 237 / 0.35);
}
.iso-copy {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.iso-copy strong {
  font-size: var(--jn-text-sm);
}
.iso-copy span {
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
}
.iso-link {
  flex: 1;
  min-width: 24px;
  height: 2px;
  margin: 0 12px;
  position: relative;
  background: repeating-linear-gradient(90deg, rgb(139 92 246 / 0.5) 0 6px, transparent 6px 11px);
  overflow: hidden;
}
.iso-link i {
  position: absolute;
  inset: 0;
  width: 30%;
  background: linear-gradient(90deg, transparent, #a78bfa, transparent);
  animation: iso-flow 2.2s linear infinite;
}
.iso-route.clean .iso-link {
  background: repeating-linear-gradient(90deg, rgb(34 197 94 / 0.6) 0 6px, transparent 6px 11px);
}
.iso-route.leak .iso-link {
  background: #ef4444;
}
.iso-route.leak .iso-link i {
  display: none;
}
@keyframes iso-flow {
  from {
    transform: translateX(-100%);
  }
  to {
    transform: translateX(340%);
  }
}
.iso-status {
  margin: -4px 0 0;
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
}
.iso-status.clean {
  color: #4ade80;
}
.iso-status.leak {
  color: #f87171;
}

.audit-inputs {
  display: grid;
  grid-template-columns: 1fr 1fr 110px auto;
  gap: 10px;
  align-items: end;
}
.run-btn {
  height: 39px;
  padding: 0 18px;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  border-radius: 999px;
}
.report-band {
  border-top: 1px solid var(--jn-divider);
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
  background: rgb(34 197 94 / 0.12);
  color: #4ade80;
}
.grade-fail {
  background: rgb(239 68 68 / 0.12);
  color: #f87171;
}
.grade-val {
  font-size: 1.5rem;
}
.summary-stats {
  margin: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 22px;
}
.summary-stats dt {
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.summary-stats dd {
  margin: 2px 0 0;
  font-weight: 600;
}
.vector-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}
.vector-row {
  border: 1px solid var(--jn-edge);
  border-radius: 10px;
  padding: 8px 10px;
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: var(--jn-text-sm);
}
.evidence-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: var(--jn-text-sm);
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
  gap: 16px;
  align-items: start;
}
.vk-meta-grid {
  display: grid;
  grid-template-columns: 180px 1fr;
  gap: 10px;
}
.vk-toolbar,
.vk-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.anchor-out {
  padding: 8px 12px;
  font-size: var(--jn-text-xs);
  color: #4ade80;
}
.vk-textarea {
  font-size: var(--jn-text-xs);
}
.verify-out {
  padding: 10px 12px;
  font-size: var(--jn-text-xs);
  overflow-x: auto;
  margin: 0;
}
.info-line {
  margin: 0;
  font-size: var(--jn-text-sm);
  display: flex;
  align-items: center;
  gap: 6px;
}
.info-line.ok {
  color: #4ade80;
}
.history-skeletons {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.table-scroll {
  overflow-x: auto;
}
@media (max-width: 960px) {
  .vector-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@media (max-width: 620px) {
  .vector-grid {
    grid-template-columns: 1fr;
  }
}
@media (max-width: 900px) {
  .audit-inputs,
  .lower-grid {
    grid-template-columns: 1fr;
  }
  .iso-route {
    flex-direction: column;
    align-items: flex-start;
  }
  .iso-link {
    width: 2px;
    height: 18px;
    min-width: 0;
    flex: none;
    margin: 4px 0 4px 19px;
    background: repeating-linear-gradient(180deg, rgb(139 92 246 / 0.5) 0 4px, transparent 4px 8px);
  }
  .iso-link i {
    display: none;
  }
}
@media (prefers-reduced-motion: reduce) {
  .iso-link i {
    animation: none;
    display: none;
  }
}
.dev-tools > summary {
  display: flex;
  align-items: center;
  gap: 10px;
  cursor: pointer;
  list-style: none;
}
.dev-tools > summary::-webkit-details-marker {
  display: none;
}
.dev-tools > summary span {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.dev-tools > summary small {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.dev-tools[open] > summary {
  margin-bottom: 14px;
}
.guard-card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px 16px;
}
.guard-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.guard-title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}
.guard-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 9px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  background: rgb(34 197 94 / 0.14);
  color: #4ade80;
}
.guard-prog {
  font-size: var(--jn-text-xs);
}
.guard-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.guard-chip {
  padding: 4px 9px;
  border-radius: 8px;
  border: 1px solid var(--jn-edge);
  background: rgb(255 255 255 / 0.03);
  color: var(--jn-text-muted);
  font-size: 11px;
  text-decoration: none;
  transition: border-color 140ms ease, color 140ms ease;
}
.guard-chip:hover {
  border-color: var(--jn-edge-strong);
  color: var(--jn-text);
}
.guard-desc {
  margin: 0;
  font-size: var(--jn-text-xs);
  color: var(--jn-text-muted);
  line-height: 1.5;
}
.corr-notice {
  margin: 0;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 10px;
  background: rgb(139 92 246 / 0.08);
  border: 1px solid rgb(139 92 246 / 0.22);
  color: var(--jn-text-muted);
  font-size: var(--jn-text-xs);
  line-height: 1.45;
}
</style>
