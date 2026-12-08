<script setup lang="ts">
/**
 * Your Shield, in three plain steps: unlock it with your PIN, add funds through the
 * Privacy Cash pool, and withdraw to a fresh address. The pool's internals (buckets,
 * proofs, relays) live on the Privacy Proof page for anyone who wants to check them.
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import MIcon from './ui/MIcon.vue';
import PrivacyCashMark from './PrivacyCashMark.vue';
import TokenIcon from './TokenIcon.vue';
import UiModal from './ui/UiModal.vue';
import { useJanusApi, type GasSwapOrderRes } from '../composables/useJanusApi';
import { useOnboarding } from '../composables/useOnboarding';
import { usePhoenixTrade } from '../composables/usePhoenixTrade';
import {
  buildAssertExitUnlinkabilityIx,
  decryptNotesBackup,
  encryptNotesBackup,
  useSessionKey,
  validateExitTarget,
  weakPinReason,
} from '../composables/useSessionKey';
import { ed25519 } from '@noble/curves/ed25519.js';
import { signBase64TxWithKeypair, useSolanaWallet } from '../composables/useSolanaWallet';
import type { PendingPrivacyNote } from '../composables/usePrivacyCashFlow';
import { useToast } from '../composables/useToast';
import { shortAddress } from '../composables/walletState';
import { useJudgeDemo } from '../composables/useJudgeDemo';

const USDC_MINT = 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void; (e: 'open-connect'): void }>();

const api = useJanusApi();
const toast = useToast();
const { sessionModalTab, feesModalOpen, openGasOnSession, markShield, hasShield } = useOnboarding();
const phoenixTrade = usePhoenixTrade();
const { demoMode, demoPhxCrossUsd, adjustDemoBalances, moveDemoPhoenixToShield } = useJudgeDemo();
const { activeSession, vaultBalances, refreshVaultBalances, deriveAndActivate, clearActiveSession } = useSessionKey();
const { rootPubkey, signMessage, signRootTransaction } = useSolanaWallet();

const tab = ref<'unlock' | 'fund' | 'withdraw'>('unlock');
const pin = ref('');
const showPin = ref(false);
const busy = ref(false);
const withdrawing = ref(false);
const phoenixBusy = ref(false);
const errorMsg = ref<string | null>(null);
const copied = ref(false);
const telemetry = ref<any>(null);
const phoenixCrossUsd = ref(0);
const demoPoolNotes = ref<PendingPrivacyNote[]>([]);
const demoShieldExitNotes = ref<PendingPrivacyNote[]>([]);
const backupInput = ref<HTMLInputElement | null>(null);

// In-app Privacy Cash Cash-In state
const FUND_PRESETS = [5, 10, 25, 50, 100] as const;
const fundUsd = ref<number>(10);
const fundAutoDeliver = ref(false);
const fundBusy = ref(false);
const fundStage = ref<string | null>(null);
const pendingRootNotes = ref<PendingPrivacyNote[]>([]);
const pendingShieldNotes = ref<PendingPrivacyNote[]>([]);

const exitMode = ref<'direct' | 'privacy_cash'>('privacy_cash');
const exitAutoDeliver = ref(false);
const exitStage = ref<string | null>(null);
const exitRecipient = ref('');
const exitOk = ref(false);
const exitAsset = ref<'USDC' | 'SOL'>('USDC');
const exitAmount = ref<number | null>(null);

// 1-click gasless USDC -> SOL gas swap via Jupiter Ultra v1
const GAS_PRESETS = [
  { usd: 0.5, label: 'Predictions' },
  { usd: 1, label: 'Perps' },
  { usd: 2, label: 'Extra Gas' },
] as const;
const gasOpen = ref(false);
const gasUsd = ref<number>(1);
const gasQuote = ref<GasSwapOrderRes | null>(null);
const gasQuoteAt = ref(0);
const gasQuoting = ref(false);
const gasSwapping = ref(false);
const gasErr = ref<string | null>(null);
let gasQuoteTimer: ReturnType<typeof setTimeout> | null = null;
onBeforeUnmount(() => {
  if (gasQuoteTimer) clearTimeout(gasQuoteTimer);
});

watch(
  () => [props.open, activeSession.value?.pubkey, vaultBalances.value?.sol, vaultBalances.value?.usdc] as const,
  ([isOpen, pubkey, sol, usdc]) => {
    if (!isOpen || !pubkey) return;
    if (typeof sol === 'number' && typeof usdc === 'number' && sol < 0.005 && usdc >= 0.25) {
      gasOpen.value = true;
      gasUsd.value = usdc >= 1 ? 1 : usdc >= 0.5 ? 0.5 : 0.25;
    }
  },
);

async function fetchGasQuote() {
  if (!activeSession.value) return;
  const amt = Number(gasUsd.value || 0);
  const availUsdc = vaultBalances.value?.usdc ?? 0;
  if (!Number.isFinite(amt) || amt < 0.25) {
    gasQuote.value = null;
    gasErr.value = amt > 0 ? 'Minimum gas swap is $0.25 USDC.' : null;
    return;
  }
  if (availUsdc < amt) {
    gasQuote.value = null;
    gasErr.value = availUsdc < 0.25 ? null : `Only $${availUsdc.toFixed(2)} USDC available in your Shield.`;
    return;
  }
  gasQuoting.value = true;
  gasErr.value = null;
  try {
    const q = await api.buildGasSwapOrder(activeSession.value.pubkey, Math.round(amt * 1_000_000));
    gasQuote.value = q;
    gasQuoteAt.value = Date.now();
  } catch (err) {
    gasQuote.value = null;
    gasErr.value = err instanceof Error ? err.message : String(err);
  } finally {
    gasQuoting.value = false;
  }
}

watch(
  () => [props.open, tab.value, gasOpen.value, gasUsd.value, activeSession.value?.pubkey, vaultBalances.value?.usdc] as const,
  ([isOpen, curTab, gOpen]) => {
    if (gasQuoteTimer) {
      clearTimeout(gasQuoteTimer);
      gasQuoteTimer = null;
    }
    if (!isOpen || curTab !== 'unlock' || !gOpen || !activeSession.value) return;
    gasQuoteTimer = setTimeout(() => {
      void fetchGasQuote();
    }, 350);
  },
);

function selectGasPreset(usd: number) {
  gasUsd.value = usd;
}

function openGasRefill() {
  tab.value = 'unlock';
  gasOpen.value = true;
  const avail = vaultBalances.value?.usdc ?? 0;
  if (avail >= 0.25 && gasUsd.value > avail) {
    gasUsd.value = avail >= 1 ? 1 : avail >= 0.5 ? 0.5 : 0.25;
  }
}

async function executeGasRefill() {
  if (!activeSession.value) return;
  const amt = Number(gasUsd.value || 0);
  if (!Number.isFinite(amt) || amt < 0.25) {
    gasErr.value = 'Minimum gas swap is $0.25 USDC.';
    return;
  }
  if (demoMode.value) {
    if ((vaultBalances.value?.usdc ?? 0) < amt) {
      gasErr.value = `Only $${(vaultBalances.value?.usdc ?? 0).toFixed(2)} simulated USDC available.`;
      return;
    }
    const simSol = Number((amt / 62).toFixed(4));
    adjustDemoBalances(-amt, simSol);
    toast.success('Simulated SOL Gas Swap', `Converted $${amt.toFixed(2)} USDC to ~${simSol.toFixed(4)} SOL ($0 simulated).`);
    gasOpen.value = false;
    return;
  }
  gasSwapping.value = true;
  gasErr.value = null;
  try {
    let order = gasQuote.value;
    if (!order || Date.now() - gasQuoteAt.value > 20_000 || order.in_amount_micro !== Math.round(amt * 1_000_000)) {
      order = await api.buildGasSwapOrder(activeSession.value.pubkey, Math.round(amt * 1_000_000));
      gasQuote.value = order;
      gasQuoteAt.value = Date.now();
    }
    const signed = signBase64TxWithKeypair(order.transaction_base64, activeSession.value.keypair, true);
    const res = await api.executeGasSwap(signed, order.request_id);
    toast.success('Got SOL Gas', `Converted $${amt.toFixed(2)} USDC to ~${order.out_sol.toFixed(4)} SOL`, res.signature);
    gasQuote.value = null;
    await refreshVaultBalances(api.getWalletBalances);
    if ((vaultBalances.value?.sol ?? 0) >= 0.015) gasOpen.value = false;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    gasErr.value = msg;
    toast.error('Gas Swap Failed', msg);
  } finally {
    gasSwapping.value = false;
  }
}

async function refreshPhoenixCollateral() {
  if (!activeSession.value) {
    phoenixCrossUsd.value = 0;
    return;
  }
  if (demoMode.value) {
    phoenixCrossUsd.value = demoPhxCrossUsd.value;
    return;
  }
  try {
    const t = await api.getPhoenixTrader(activeSession.value.pubkey);
    phoenixCrossUsd.value = Number(t.cross_collateral_usd || 0);
  } catch {
    phoenixCrossUsd.value = 0;
  }
}

onMounted(async () => {
  try {
    telemetry.value = await api.getPrivacyTelemetry();
  } catch {
    // Pool stats are a nice-to-have; the steps work without them.
  }
});

watch(
  () => props.open,
  (isOpen) => {
    errorMsg.value = null;
    if (isOpen) {
      if (openGasOnSession.value) {
        tab.value = 'unlock';
        gasOpen.value = true;
        openGasOnSession.value = false;
      } else if (sessionModalTab.value === 'fund' || sessionModalTab.value === 'withdraw') {
        tab.value = sessionModalTab.value;
      } else {
        tab.value = activeSession.value ? 'unlock' : 'unlock';
      }
      sessionModalTab.value = 'unlock';
      if (activeSession.value) {
        void refreshVaultBalances(api.getWalletBalances);
        void refreshPhoenixCollateral();
      }
      void syncPendingNotes();
    }
  },
  { immediate: true },
);
watch(tab, () => {
  errorMsg.value = null;
  fundStage.value = null;
  exitStage.value = null;
});

async function reconcilePendingScope(
  notes: PendingPrivacyNote[],
  scope: 'root' | 'shield',
  vk: Uint8Array,
): Promise<boolean> {
  const unconfirmed = notes.filter((n) => n.unconfirmed);
  if (!unconfirmed.length) return false;
  const mod = await import('../composables/usePrivacyCashFlow');
  let changed = false;
  for (const note of unconfirmed) {
    try {
      const r = await mod.reconcileUnconfirmedNote({
        note,
        api,
        viewingKeyBytes: vk,
        noteScope: scope,
        deleteIfExpired: false,
      });
      if (r.status === 'confirmed') changed = true;
    } catch {
      // Keep unconfirmed note untouched on transient check failures.
    }
  }
  return changed;
}

async function syncPendingNotes() {
  if (demoMode.value) {
    pendingRootNotes.value = demoPoolNotes.value;
    pendingShieldNotes.value = demoShieldExitNotes.value;
    return;
  }
  try {
    const mod = await import('../composables/usePrivacyCashFlow');
    const vk = activeSession.value?.viewingKeyBytes;
    if (vk) {
      let rootList = rootPubkey.value
        ? await mod.readPendingPrivacyNotesEncrypted(rootPubkey.value, vk, 'root')
        : [];
      let shieldList = activeSession.value?.pubkey
        ? await mod.readPendingPrivacyNotesEncrypted(activeSession.value.pubkey, vk, 'shield')
        : [];
      pendingRootNotes.value = rootList;
      pendingShieldNotes.value = shieldList;

      const [rootPromoted, shieldPromoted] = await Promise.all([
        reconcilePendingScope(rootList, 'root', vk),
        reconcilePendingScope(shieldList, 'shield', vk),
      ]);
      if (rootPromoted && rootPubkey.value) {
        pendingRootNotes.value = await mod.readPendingPrivacyNotesEncrypted(rootPubkey.value, vk, 'root');
      }
      if (shieldPromoted && activeSession.value?.pubkey) {
        pendingShieldNotes.value = await mod.readPendingPrivacyNotesEncrypted(activeSession.value.pubkey, vk, 'shield');
      }
    } else {
      pendingRootNotes.value = [];
      pendingShieldNotes.value = [];
    }
  } catch {
    pendingRootNotes.value = [];
    pendingShieldNotes.value = [];
  }
}

async function dismissPendingNote(note: PendingPrivacyNote, scope: 'root' | 'shield') {
  if (!note.unconfirmed) return;
  if (!activeSession.value?.viewingKeyBytes) return;
  try {
    const mod = await import('../composables/usePrivacyCashFlow');
    const res = await mod.reconcileUnconfirmedNote({
      note,
      api,
      viewingKeyBytes: activeSession.value.viewingKeyBytes,
      noteScope: scope,
      deleteIfExpired: true,
    });
    await syncPendingNotes();
    if (res.status === 'confirmed') {
      toast.success('Deposit Found in Pool', 'This deposit landed on-chain and is ready to deliver.');
    } else if (res.status === 'too_recent') {
      toast.info(
        'Wait Before Dismissing',
        `Wait ${res.waitSeconds}s for the 10 min confirmation & indexer window to expire before removing this note.`,
      );
    } else if (res.status === 'dismissed') {
      toast.info('Unconfirmed Entry Removed', 'Verified not in the pool after blockhash expiry.');
    }
  } catch {
    toast.error('Could Not Verify Pool Status', 'Left the saved note in place so nothing can be lost.');
  }
}

async function exportNotesBackup(scope: 'root' | 'shield') {
  if (typeof window === 'undefined') return;
  if (!activeSession.value) {
    errorMsg.value = 'Unlock your Shield first so Janus can encrypt the backup with XChaCha20-Poly1305.';
    return;
  }
  const scopedNotes = scope === 'root' ? pendingRootNotes.value : pendingShieldNotes.value;
  if (!scopedNotes.length) {
    toast.info(
      scope === 'root' ? 'No Pool Deposits to Back Up' : 'No Queued Shield Exits to Back Up',
      'Notes only need backup while waiting inside the Privacy Cash pool.',
    );
    return;
  }
  const encrypted = await encryptNotesBackup(scopedNotes, activeSession.value.viewingKeyBytes, scope);
  const blob = new Blob([JSON.stringify(encrypted, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download =
    scope === 'root'
      ? `janus-pool-deposit-backup-${Date.now()}.enc.json`
      : `janus-shield-exit-backup-${Date.now()}.enc.json`;
  a.click();
  URL.revokeObjectURL(url);
  toast.success(
    'Encrypted Backup Exported',
    `Saved ${scopedNotes.length} note(s) sealed with XChaCha20-Poly1305 (zero plaintext addresses).`,
  );
}

function triggerImportBackup() {
  backupInput.value?.click();
}

async function handleImportBackupFile(ev: Event) {
  const input = ev.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  try {
    const parsed = JSON.parse(await file.text());
    let imported: PendingPrivacyNote[];
    if (parsed?.schema === 'janus.notes_backup.v3.xchacha20poly1305') {
      if (!activeSession.value) {
        throw new Error('Unlock your Shield first to decrypt this encrypted backup.');
      }
      imported = await decryptNotesBackup<PendingPrivacyNote>(parsed, activeSession.value.viewingKeyBytes);
    } else {
      const unified: PendingPrivacyNote[] = Array.isArray(parsed?.notes) ? parsed.notes : [];
      const roots: PendingPrivacyNote[] = Array.isArray(parsed?.pendingRootNotes) ? parsed.pendingRootNotes : [];
      const shields: PendingPrivacyNote[] = Array.isArray(parsed?.pendingShieldNotes) ? parsed.pendingShieldNotes : [];
      imported = [...unified, ...roots, ...shields];
    }
    const valid = imported.filter((n) => Boolean(n?.commitment && n?.encryptedHex && n?.ownerPubkey));
    if (demoMode.value) {
      for (const n of valid) {
        if (activeSession.value && n.ownerPubkey === activeSession.value.pubkey) {
          demoShieldExitNotes.value = [n, ...demoShieldExitNotes.value];
        } else {
          demoPoolNotes.value = [n, ...demoPoolNotes.value];
        }
      }
    } else {
      const mod = await import('../composables/usePrivacyCashFlow');
      const vk = activeSession.value?.viewingKeyBytes;
      if (!vk) {
        throw new Error('Unlock your Private Wallet first so imported notes stay encrypted.');
      }
      for (const note of valid) {
        const scope = activeSession.value && note.ownerPubkey === activeSession.value.pubkey ? 'shield' : 'root';
        await mod.addPendingPrivacyNoteEncrypted(note, vk, scope);
      }
    }
    await syncPendingNotes();
    toast.success('Backup Imported', `Loaded ${valid.length} pending Privacy Cash note(s).`);
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : 'Invalid backup JSON file.';
  }
}

watch([rootPubkey, () => activeSession.value?.pubkey], () => {
  void syncPendingNotes();
}, { immediate: true });

watch(exitMode, (m) => {
  errorMsg.value = null;
  exitStage.value = null;
  if (m === 'privacy_cash') {
    exitAsset.value = 'USDC';
  } else {
    exitOk.value = false;
  }
});

const fmt = (n: unknown) => (typeof n === 'number' ? new Intl.NumberFormat('en-US').format(n) : '...');
const usdcSet = computed(() => telemetry.value?.trees?.usdc?.next_index ?? null);
const solSet = computed(() => telemetry.value?.trees?.sol?.next_index ?? null);
const pinOk = computed(() => pin.value.trim().length >= 6);
const nowUnix = () => Math.floor(Date.now() / 1000);
const isPresetFund = computed(() => FUND_PRESETS.some((p) => Math.abs(Number(fundUsd.value || 0) - p) < 1e-6));
const isPresetExit = computed(() => FUND_PRESETS.some((p) => Math.abs(Number(exitAmount.value || 0) - p) < 1e-6));
const fundCorrelationTip = computed(() => {
  const shortDwell = pendingRootNotes.value.some((n) => n.createdAtUnix && nowUnix() - n.createdAtUnix < 900);
  if (fundAutoDeliver.value) {
    return 'Privacy tip: Delivering immediately pairs deposit & payout times on-chain. Wait 15+ min in the pool for stronger privacy.';
  }
  if (fundUsd.value && !isPresetFund.value) {
    return 'Privacy tip: Choosing a round preset ($5, $10, $25, $50, $100) helps your deposit blend in with other traders.';
  }
  if (shortDwell) {
    return 'Privacy tip: A pending deposit is under 15 min old. Waiting a bit longer lets other traders deposit after you.';
  }
  return null;
});
const exitCorrelationTip = computed(() => {
  const shortDwell = pendingShieldNotes.value.some((n) => n.createdAtUnix && nowUnix() - n.createdAtUnix < 900);
  if (exitAutoDeliver.value) {
    return 'Privacy tip: Delivering right away links exit timing closely to the pool deposit. Queue in pool (15+ min) for better separation.';
  }
  if (exitAmount.value && !isPresetExit.value) {
    return 'Privacy tip: Using a round bucket ($5, $10, $25, $50, $100) makes cash-out amounts harder to pair.';
  }
  if (shortDwell) {
    return 'Privacy tip: Your queued cash-out is under 15 min old. Waiting a few minutes lets more pool traffic accumulate.';
  }
  return null;
});

const maxExitAmount = computed(() => {
  if (!vaultBalances.value) return 0;
  if (exitAsset.value === 'USDC') {
    return Math.floor(vaultBalances.value.usdc * 1_000_000) / 1_000_000;
  }
  return Math.max(0, Math.floor((vaultBalances.value.sol - 0.002) * 1_000_000) / 1_000_000);
});

function setMaxExit() {
  exitAmount.value = maxExitAmount.value;
}

async function unlock() {
  errorMsg.value = null;
  if (!rootPubkey.value) {
    emit('close');
    emit('open-connect');
    return;
  }
  if (!pinOk.value) {
    errorMsg.value = 'Your PIN needs at least 6 characters.';
    return;
  }
  // Only screen PINs being chosen for the first time, so existing Shields always stay unlockable.
  const weak = hasShield(rootPubkey.value) ? null : weakPinReason(pin.value);
  if (weak) {
    errorMsg.value = weak;
    return;
  }
  busy.value = true;
  try {
    await api.screenWallet(rootPubkey.value);
    await deriveAndActivate({ signMessage, sessionPin: pin.value, sessionIndex: 0 });
    if (rootPubkey.value) markShield(rootPubkey.value);
    pin.value = '';
    await refreshVaultBalances(api.getWalletBalances);
    await refreshPhoenixCollateral();
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

function lockShield() {
  clearActiveSession();
  void import('../composables/usePrivacyCashFlow').then((m) => m.clearPrivacyCashCache());
}

async function copyShield() {
  if (!activeSession.value) return;
  try {
    await navigator.clipboard.writeText(activeSession.value.pubkey);
    copied.value = true;
    setTimeout(() => (copied.value = false), 1500);
  } catch {
    // Clipboard unavailable: the address is shown in full to copy by hand.
  }
}

async function fundShieldPrivately() {
  errorMsg.value = null;
  fundStage.value = null;
  if (!rootPubkey.value) {
    emit('close');
    emit('open-connect');
    return;
  }
  if (!activeSession.value) {
    tab.value = 'unlock';
    errorMsg.value = 'Unlock your Shield first so Janus knows where to deliver your funds.';
    return;
  }
  const amt = Number(fundUsd.value || 0);
  if (!Number.isFinite(amt) || amt < 2.5) {
    errorMsg.value = 'Minimum private funding amount is $2.50 USDC.';
    return;
  }
  if (demoMode.value) {
    const netUsd = Math.max(0.1, Number((amt * 0.9965 - 0.38).toFixed(2)));
    if (!fundAutoDeliver.value) {
      const note: PendingPrivacyNote = {
        ownerPubkey: rootPubkey.value,
        amountMicro: String(Math.round(amt * 1_000_000)),
        blinding: 'sim_blinding',
        index: (usdcSet.value ?? 109_800) + demoPoolNotes.value.length + 1,
        mintAddress: USDC_MINT,
        commitment: `sim_commit_${Date.now().toString(36)}`,
        encryptedHex: '00',
        depositSignature: `sim_pc_dep_${Date.now().toString(36)}`,
        createdAtUnix: Math.floor(Date.now() / 1000),
      };
      demoPoolNotes.value = [note, ...demoPoolNotes.value];
      await syncPendingNotes();
      toast.success(`Simulated Pool Deposit (+$${amt.toFixed(2)} USDC)`, 'Held in pool. Click Deliver to Shield when ready.');
      return;
    }
    adjustDemoBalances(netUsd);
    toast.success(`Simulated Shield Funding (+$${netUsd.toFixed(2)} USDC)`, 'Simulated Privacy Cash relay ($0 real funds).');
    tab.value = 'unlock';
    return;
  }
  fundBusy.value = true;
  try {
    await api.screenWallet(rootPubkey.value);
    const mod = await import('../composables/usePrivacyCashFlow');
    const { note, keys, signature, indexingPending } = await mod.depositUsdcToPrivacyCash({
      amountUsdc: amt,
      signerPubkey: rootPubkey.value,
      signMessage,
      signTransaction: signRootTransaction,
      api,
      viewingKeyBytes: activeSession.value.viewingKeyBytes,
      noteScope: 'root',
      onStage: (s) => (fundStage.value = s),
    });
    await syncPendingNotes();
    if (!fundAutoDeliver.value || indexingPending) {
      toast.success(
        `Deposited $${amt.toFixed(2)} USDC into Pool`,
        indexingPending
          ? 'Pool indexer is still catching up. Click Deliver to Shield in a few seconds.'
          : 'Wait for a few other deposits if desired, then click Deliver to Shield.',
        signature,
      );
      fundStage.value = null;
      return;
    }
    const wd = await mod.withdrawNoteFromPrivacyCash({
      note,
      keys,
      recipientPubkey: activeSession.value.pubkey,
      api,
      viewingKeyBytes: activeSession.value.viewingKeyBytes,
      noteScope: 'root',
      onStage: (s) => (fundStage.value = s),
    });
    await syncPendingNotes();
    toast.success(
      `Funded Shield +$${wd.netUsdc.toFixed(2)} USDC`,
      `Delivered privately via Privacy Cash ($${wd.feeUsdc.toFixed(2)} relayer + rent fee).`,
      wd.signature,
    );
    await refreshVaultBalances(api.getWalletBalances);
    tab.value = 'unlock';
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
    toast.error('Private Funding Failed', errorMsg.value);
  } finally {
    fundBusy.value = false;
    fundStage.value = null;
    await syncPendingNotes();
  }
}

async function deliverPendingNote(note: PendingPrivacyNote) {
  errorMsg.value = null;
  fundStage.value = null;
  if (!rootPubkey.value) return;
  if (!activeSession.value) {
    tab.value = 'unlock';
    errorMsg.value = 'Unlock your Shield to receive the pooled note.';
    return;
  }
  if (demoMode.value) {
    const gross = Number(note.amountMicro) / 1_000_000;
    const net = Math.max(0.1, Number((gross * 0.9965 - 0.38).toFixed(2)));
    demoPoolNotes.value = demoPoolNotes.value.filter((n) => n.commitment !== note.commitment);
    adjustDemoBalances(net);
    await syncPendingNotes();
    toast.success(`Simulated Pool Delivery (+$${net.toFixed(2)} USDC)`, 'Delivered to demo Shield ($0 simulated).');
    tab.value = 'unlock';
    return;
  }
  fundBusy.value = true;
  try {
    const mod = await import('../composables/usePrivacyCashFlow');
    const keys = await mod.getPrivacyCashKeys(rootPubkey.value, signMessage);
    const wd = await mod.withdrawNoteFromPrivacyCash({
      note,
      keys,
      recipientPubkey: activeSession.value.pubkey,
      api,
      viewingKeyBytes: activeSession.value.viewingKeyBytes,
      noteScope: 'root',
      onStage: (s) => (fundStage.value = s),
    });
    await syncPendingNotes();
    if (wd.alreadySpent) {
      toast.info('Already Delivered', 'This pooled note was already spent on-chain. Your balance has been refreshed.');
      await refreshVaultBalances(api.getWalletBalances);
      return;
    }
    toast.success(
      `Delivered +$${wd.netUsdc.toFixed(2)} USDC to Shield`,
      `0 links to your Root wallet ($${wd.feeUsdc.toFixed(2)} relayer fee).`,
      wd.signature,
    );
    await refreshVaultBalances(api.getWalletBalances);
    tab.value = 'unlock';
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
    toast.error('Pool Delivery Failed', errorMsg.value);
  } finally {
    fundBusy.value = false;
    fundStage.value = null;
    await syncPendingNotes();
  }
}

async function deliverPendingShieldNote(note: PendingPrivacyNote) {
  errorMsg.value = null;
  exitStage.value = null;
  if (!activeSession.value) return;
  const recipientStr = exitRecipient.value.trim();
  if (!recipientStr) {
    errorMsg.value = 'Enter the destination Solana address above before completing the queued payout.';
    return;
  }
  if (demoMode.value) {
    await api.screenWallet(recipientStr);
    const gross = Number(note.amountMicro) / 1_000_000;
    const netUsdc = Math.max(0.1, Number((gross * 0.9965 - 0.38).toFixed(2)));
    demoShieldExitNotes.value = demoShieldExitNotes.value.filter((n) => n.commitment !== note.commitment);
    await syncPendingNotes();
    toast.success(`Simulated Private Payout (+$${netUsdc.toFixed(2)} USDC)`, `Delivered to ${shortAddress(recipientStr, 5)} ($0 simulated).`);
    return;
  }
  withdrawing.value = true;
  try {
    await api.screenWallet(recipientStr);
    const mod = await import('../composables/usePrivacyCashFlow');
    const kp = activeSession.value.keypair;
    const keys = await mod.getPrivacyCashKeys(kp.publicKey.toBase58(), async (msg) =>
      ed25519.sign(msg, kp.secretKey.slice(0, 32)),
    );
    const wd = await mod.withdrawNoteFromPrivacyCash({
      note,
      keys,
      recipientPubkey: recipientStr,
      api,
      viewingKeyBytes: activeSession.value.viewingKeyBytes,
      noteScope: 'shield',
      onStage: (s) => (exitStage.value = s),
    });
    await syncPendingNotes();
    if (wd.alreadySpent) {
      toast.info('Already Paid Out', 'This pooled note was already spent on-chain. Your balance has been refreshed.');
      await refreshVaultBalances(api.getWalletBalances);
      return;
    }
    toast.success(
      `Private Exit: +$${wd.netUsdc.toFixed(2)} USDC`,
      'Recovered queued pool payout with 0 link to your Shield.',
      wd.signature,
    );
    await refreshVaultBalances(api.getWalletBalances);
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
    toast.error('Private Payout Recovery Failed', errorMsg.value);
  } finally {
    withdrawing.value = false;
    exitStage.value = null;
    await syncPendingNotes();
  }
}

async function executePrivateCashOut() {
  errorMsg.value = null;
  exitStage.value = null;
  if (!activeSession.value) return;
  const recipientStr = exitRecipient.value.trim();
  if (exitAutoDeliver.value && !recipientStr) {
    errorMsg.value = 'Enter a destination Solana address.';
    return;
  }
  const amt = Number(exitAmount.value || 0);
  if (!Number.isFinite(amt) || amt < 2.5) {
    errorMsg.value = 'Minimum private Privacy Cash exit is $2.50 USDC.';
    return;
  }
  if (amt > maxExitAmount.value + 1e-9) {
    errorMsg.value = 'Insufficient USDC in your Shield.';
    return;
  }
  if ((vaultBalances.value?.sol ?? 0) < 0.0025) {
    errorMsg.value = 'Your Shield needs ~0.003 SOL gas to deposit into Privacy Cash.';
    return;
  }
  if (demoMode.value) {
    if (exitAutoDeliver.value) {
      await api.screenWallet(recipientStr);
      const netUsdc = Math.max(0.1, Number((amt * 0.9965 - 0.38).toFixed(2)));
      adjustDemoBalances(-amt);
      toast.success(`Simulated Private Exit (+$${netUsdc.toFixed(2)} USDC)`, `Simulated exit to ${shortAddress(recipientStr, 5)} ($0 real funds).`);
      exitAmount.value = null;
      return;
    }
    const note: PendingPrivacyNote = {
      ownerPubkey: activeSession.value.pubkey,
      amountMicro: String(Math.round(amt * 1_000_000)),
      blinding: 'sim_exit_blinding',
      index: (usdcSet.value ?? 109_800) + demoShieldExitNotes.value.length + 1,
      mintAddress: USDC_MINT,
      commitment: `sim_exit_${Date.now().toString(36)}`,
      encryptedHex: '00',
      depositSignature: `sim_pc_exit_${Date.now().toString(36)}`,
      createdAtUnix: Math.floor(Date.now() / 1000),
    };
    adjustDemoBalances(-amt);
    demoShieldExitNotes.value = [note, ...demoShieldExitNotes.value];
    await syncPendingNotes();
    toast.success(`Simulated Exit Queued ($${amt.toFixed(2)} USDC)`, 'Held in pool for ΔN timing separation. Click Finish Private Payout when ready.');
    exitAmount.value = null;
    return;
  }
  withdrawing.value = true;
  try {
    const mod = await import('../composables/usePrivacyCashFlow');
    if (!exitAutoDeliver.value) {
      const { signature, indexingPending } = await mod.depositShieldToPrivacyCash({
        amountUsdc: amt,
        shieldKeypair: activeSession.value.keypair,
        api,
        viewingKeyBytes: activeSession.value.viewingKeyBytes,
        onStage: (s) => (exitStage.value = s),
      });
      await syncPendingNotes();
      toast.success(
        `Queued $${amt.toFixed(2)} USDC Exit in Pool`,
        indexingPending
          ? 'Pool indexer is catching up. Wait a moment for ΔN volume, then click Finish Private Payout.'
          : 'Wait for incoming pool deposits (ΔN), then enter a destination and click Finish Private Payout.',
        signature,
      );
      exitAmount.value = null;
      await refreshVaultBalances(api.getWalletBalances);
      return;
    }
    await api.screenWallet(recipientStr);
    const res = await mod.privateCashOutFromShield({
      amountUsdc: amt,
      shieldKeypair: activeSession.value.keypair,
      recipientPubkey: recipientStr,
      api,
      viewingKeyBytes: activeSession.value.viewingKeyBytes,
      onStage: (s) => (exitStage.value = s),
    });
    toast.success(
      `Private Exit: +$${res.netUsdc.toFixed(2)} USDC`,
      `Sent through Privacy Cash pool with 0 link to your Shield.`,
      res.withdrawSig,
    );
    exitAmount.value = null;
    await refreshVaultBalances(api.getWalletBalances);
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
    toast.error('Private Exit Failed', errorMsg.value);
  } finally {
    withdrawing.value = false;
    exitStage.value = null;
    await syncPendingNotes();
  }
}

async function checkExit() {
  errorMsg.value = null;
  exitOk.value = false;
  if (!rootPubkey.value) {
    emit('close');
    emit('open-connect');
    return;
  }
  busy.value = true;
  try {
    const recipient = exitRecipient.value.trim();
    validateExitTarget(rootPubkey.value, recipient);
    await api.screenWallet(recipient);
    await api.checkExitPolicy(rootPubkey.value, recipient);
    exitOk.value = true;
    if (!exitAmount.value && maxExitAmount.value > 0) {
      exitAmount.value = maxExitAmount.value;
    }
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function executeWithdraw() {
  errorMsg.value = null;
  if (!activeSession.value || !exitOk.value) return;
  const amt = Number(exitAmount.value || 0);
  if (!Number.isFinite(amt) || amt <= 0) {
    errorMsg.value = 'Enter an amount to withdraw.';
    return;
  }
  if (amt > maxExitAmount.value + 1e-9) {
    errorMsg.value = `Insufficient ${exitAsset.value} in your Shield for this transfer and fees.`;
    return;
  }
  if (demoMode.value) {
    const recipientStr = exitRecipient.value.trim();
    if (exitAsset.value === 'USDC') adjustDemoBalances(-amt);
    else adjustDemoBalances(0, -amt);
    toast.success(`Simulated Exit (${amt} ${exitAsset.value})`, `Sent cleanly to ${shortAddress(recipientStr, 5)} ($0 simulated).`);
    exitAmount.value = null;
    return;
  }
  withdrawing.value = true;
  try {
    const recipientStr = exitRecipient.value.trim();
    const shieldKp = activeSession.value.keypair;
    const [{ ComputeBudgetProgram, PublicKey, SystemProgram, TransactionInstruction, TransactionMessage, VersionedTransaction }, ctx] =
      await Promise.all([import('@solana/web3.js'), api.getExecContext()]);

    const toPk = new PublicKey(recipientStr);
    const ixs: any[] = [
      ComputeBudgetProgram.setComputeUnitLimit({ units: exitAsset.value === 'USDC' ? 85_000 : 25_000 }),
      ComputeBudgetProgram.setComputeUnitPrice({ microLamports: ctx.cu_price_micro_lamports }),
    ];

    if (rootPubkey.value) {
      ixs.push(
        await buildAssertExitUnlinkabilityIx({
          sessionSigner: shieldKp.publicKey,
          rootPubkey: new PublicKey(rootPubkey.value),
        }),
      );
    }

    if (exitAsset.value === 'SOL') {
      const lamports = Math.round(amt * 1_000_000_000);
      ixs.push(
        SystemProgram.transfer({
          fromPubkey: shieldKp.publicKey,
          toPubkey: toPk,
          lamports,
        }),
      );
    } else {
      const TOKEN_PROGRAM_ID = new PublicKey('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA');
      const ASSOCIATED_TOKEN_PROGRAM_ID = new PublicKey('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL');
      const mint = new PublicKey(USDC_MINT);
      const [fromAta] = PublicKey.findProgramAddressSync(
        [shieldKp.publicKey.toBytes(), TOKEN_PROGRAM_ID.toBytes(), mint.toBytes()],
        ASSOCIATED_TOKEN_PROGRAM_ID,
      );
      const [toAta] = PublicKey.findProgramAddressSync(
        [toPk.toBytes(), TOKEN_PROGRAM_ID.toBytes(), mint.toBytes()],
        ASSOCIATED_TOKEN_PROGRAM_ID,
      );
      const transferData = new Uint8Array(9);
      transferData[0] = 3; // SPL Token Transfer
      new DataView(transferData.buffer).setBigUint64(1, BigInt(Math.round(amt * 1_000_000)), true);
      ixs.push(
        new TransactionInstruction({
          programId: ASSOCIATED_TOKEN_PROGRAM_ID,
          keys: [
            { pubkey: shieldKp.publicKey, isSigner: true, isWritable: true },
            { pubkey: toAta, isSigner: false, isWritable: true },
            { pubkey: toPk, isSigner: false, isWritable: false },
            { pubkey: mint, isSigner: false, isWritable: false },
            { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
            { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
          ],
          data: new Uint8Array([1]) as any, // CreateIdempotent
        }),
        new TransactionInstruction({
          programId: TOKEN_PROGRAM_ID,
          keys: [
            { pubkey: fromAta, isSigner: false, isWritable: true },
            { pubkey: toAta, isSigner: false, isWritable: true },
            { pubkey: shieldKp.publicKey, isSigner: true, isWritable: false },
          ],
          data: transferData as any,
        }),
      );
    }

    const msg = new TransactionMessage({
      payerKey: shieldKp.publicKey,
      recentBlockhash: ctx.blockhash,
      instructions: ixs,
    }).compileToV0Message();
    const tx = new VersionedTransaction(msg);
    tx.sign([shieldKp]);

    const bytes = tx.serialize();
    const bin = Array.from(bytes, (b) => String.fromCharCode(b)).join('');
    const b64 = btoa(bin);
    const { signature } = await api.sendSignedTx(b64);

    // Wait briefly for confirmation so the balance reflects the withdrawal
    const until = Date.now() + 35_000;
    while (Date.now() < until) {
      const s = await api.getTxStatus(signature).catch(() => null);
      if (s?.status === 'confirmed') break;
      if (s?.status === 'failed') throw new Error('Withdrawal failed on-chain.');
      await new Promise((r) => setTimeout(r, 1200));
    }

    toast.success(
      `Withdrew ${amt} ${exitAsset.value}`,
      `Sent cleanly to ${shortAddress(recipientStr, 5)} (janus-guard enforced on-chain)`,
      signature,
    );
    exitAmount.value = null;
    await refreshVaultBalances(api.getWalletBalances);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    errorMsg.value = msg;
    toast.error('Withdrawal Failed', msg);
  } finally {
    withdrawing.value = false;
  }
}

async function pullFromPhoenix() {
  if (!activeSession.value || phoenixCrossUsd.value < 1) return;
  if (demoMode.value) {
    const { sig, netUsd } = moveDemoPhoenixToShield();
    toast.success(`Simulated Move: $${netUsd.toFixed(2)} USDC to Shield`, 'Instant unwrap (~0.19% Ember fee, $0 simulated).', sig);
    await refreshPhoenixCollateral();
    return;
  }
  phoenixBusy.value = true;
  errorMsg.value = null;
  try {
    const amt = Math.floor(phoenixCrossUsd.value * 1_000_000) / 1_000_000;
    const sig = await phoenixTrade.withdrawFromPhoenix(activeSession.value.keypair, amt);
    toast.success(`Moved $${amt.toFixed(2)} USDC to Shield`, 'Instant unwrap complete (~0.19% Ember fee).', sig);
    await Promise.all([refreshVaultBalances(api.getWalletBalances), refreshPhoenixCollateral()]);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    errorMsg.value = msg;
    toast.error('Phoenix Withdraw Failed', msg);
  } finally {
    phoenixBusy.value = false;
  }
}
</script>

<template>
  <UiModal :open="open" title="Private Wallet" size="md" @close="emit('close')">
    <template #icon>
      <MIcon :name="activeSession ? 'shield_lock' : 'lock'" :size="20" :fill="!!activeSession" class="ttl-icon" />
    </template>

    <nav class="tabs" aria-label="Private Wallet">
      <button type="button" :class="{ on: tab === 'unlock' }" @click="tab = 'unlock'">{{ activeSession ? 'Wallet' : 'Unlock' }}</button>
      <button type="button" :class="{ on: tab === 'fund' }" @click="tab = 'fund'">Add Funds</button>
      <button type="button" :class="{ on: tab === 'withdraw' }" @click="tab = 'withdraw'">Cash Out</button>
    </nav>

    <!-- Unlock / status -->
    <section v-if="tab === 'unlock'" class="pane">
      <template v-if="!activeSession">
        <p class="lead">Enter your PIN and approve once in your wallet. Both are required so a phished signature alone can never open your funds.</p>
        <form class="pin-row" @submit.prevent="unlock">
          <input
            v-model="pin"
            :type="showPin ? 'text' : 'password'"
            class="pin"
            placeholder="PIN (6+ characters)"
            autocomplete="off"
            autofocus
          />
          <button type="button" class="eye" :aria-label="showPin ? 'Hide PIN' : 'Show PIN'" @click="showPin = !showPin">
            <MIcon :name="showPin ? 'visibility_off' : 'key'" :size="18" />
          </button>
        </form>
        <button type="button" class="btn-primary cta" :disabled="busy || (!!rootPubkey && !pinOk)" @click="unlock">
          {{ !rootPubkey ? 'Connect Wallet' : busy ? 'Approve in Your Wallet…' : 'Unlock Private Wallet' }}
        </button>
        <p class="fine"><MIcon name="encrypted" :size="14" /> Your PIN never leaves this device. Same wallet + PIN recovers it anywhere.</p>
      </template>

      <template v-else>
        <div class="stash">
          <span class="stash-label"><MIcon name="shield_lock" :size="16" fill /> Balance</span>
          <strong class="mono">${{ vaultBalances ? vaultBalances.usdc.toFixed(2) : '…' }}</strong>
          <span class="stash-gas mono">
            <TokenIcon symbol="SOL" :size="14" /> {{ vaultBalances ? vaultBalances.sol.toFixed(4) : '…' }} SOL for fees
            <template v-if="phoenixCrossUsd > 0"> · ${{ phoenixCrossUsd.toFixed(2) }} on Phoenix</template>
          </span>
        </div>
        <div class="row-btns">
          <button type="button" class="btn-primary" @click="tab = 'fund'">Add Funds</button>
          <button type="button" class="soft" @click="gasOpen = !gasOpen"><TokenIcon symbol="SOL" :size="15" /> Get Gas</button>
          <button type="button" class="soft" @click="tab = 'withdraw'">Withdraw</button>
          <button type="button" class="soft" @click="lockShield"><MIcon name="lock" :size="16" /> Lock</button>
        </div>

        <div v-if="gasOpen" class="gas-box">
          <div class="gas-head">
            <strong>Get SOL Gas (USDC to SOL)</strong>
            <span v-if="gasQuote?.gasless" class="gas-badge">Gasless · works at 0 SOL</span>
            <span v-else class="gas-badge-muted">Works at 0 SOL</span>
          </div>
          <div class="gas-presets">
            <button
              v-for="p in GAS_PRESETS"
              :key="p.usd"
              type="button"
              :class="{ on: Number(gasUsd) === p.usd }"
              @click="selectGasPreset(p.usd)"
            >
              <span>${{ p.usd.toFixed(2) }}</span>
              <small>{{ p.label }}</small>
            </button>
          </div>
          <div class="amt-row">
            <input
              v-model.number="gasUsd"
              type="number"
              min="0.25"
              max="50"
              step="0.25"
              class="pin mono"
              placeholder="USDC amount ($0.25+)"
              aria-label="USDC amount to convert to SOL gas"
            />
            <button
              type="button"
              class="btn-primary gas-go"
              :disabled="gasSwapping || gasQuoting || !gasUsd || gasUsd < 0.25 || (vaultBalances?.usdc ?? 0) < gasUsd"
              @click="executeGasRefill"
            >
              {{ gasSwapping ? 'Swapping…' : 'Convert to SOL' }}
            </button>
          </div>
          <p v-if="gasQuoting" class="fine">Getting live gas swap quote...</p>
          <p v-else-if="gasErr" class="err">{{ gasErr }}</p>
          <p v-else-if="gasQuote" class="fine mono">
            You get ~{{ gasQuote.out_sol.toFixed(4) }} SOL · Fee ~{{ (gasQuote.fee_bps / 100).toFixed(2) }}% via Jupiter Ultra
          </p>
          <p v-else-if="(vaultBalances?.usdc ?? 0) < 0.25" class="fine">
            Add at least $0.25 USDC to your Shield first, then convert a slice here with 0 SOL needed.
          </p>
        </div>
      </template>
    </section>

    <!-- Add Funds -->
    <section v-else-if="tab === 'fund'" class="pane">
      <p class="lead">
        Add USDC privately through <PrivacyCashMark :size="16" with-name />. Nobody watching your main wallet can trace it here.
      </p>

      <div v-for="note in pendingRootNotes" :key="note.commitment" class="phx-box note-card">
        <div class="phx-copy">
          <strong>
            ${{ (Number(note.amountMicro) / 1_000_000).toFixed(2) }}
            {{ note.unconfirmed ? 'USDC unconfirmed (saved)' : 'USDC ready to deliver' }}
          </strong>
          <span v-if="note.unconfirmed">
            Relay timed out or errored before confirming. If it landed on-chain, click Deliver once indexed.
            <button type="button" class="linkish" @click="dismissPendingNote(note, 'root')">Dismiss</button>
          </span>
          <span v-else>Holding in pool for privacy · Save an encrypted backup before clearing browser storage.</span>
        </div>
        <button type="button" class="btn-primary phx-btn" :disabled="fundBusy" @click="deliverPendingNote(note)">
          {{ fundBusy ? 'Delivering…' : 'Deliver to Wallet' }}
        </button>
      </div>

      <div v-if="pendingRootNotes.length || pendingShieldNotes.length || activeSession" class="backup-bar">
        <span class="fine">Keep an encrypted-note JSON copy before clearing storage:</span>
        <div class="backup-btns">
          <button type="button" class="soft mini-act" @click="exportNotesBackup('root')">Export Encrypted Backup</button>
          <button type="button" class="soft mini-act" @click="triggerImportBackup">Import Backup</button>
        </div>
      </div>

      <div class="fund-presets">
        <button
          v-for="amt in FUND_PRESETS"
          :key="amt"
          type="button"
          :class="{ on: Number(fundUsd) === amt }"
          @click="fundUsd = amt"
        >
          <span>${{ amt }}</span>
          <small>USDC</small>
        </button>
      </div>

      <div class="amt-row">
        <input
          v-model.number="fundUsd"
          type="number"
          min="2.5"
          step="any"
          class="pin mono"
          placeholder="Amount in USDC ($2.50 min)"
          aria-label="USDC amount to fund through Privacy Cash"
        />
        <button
          type="button"
          class="btn-primary gas-go"
          :disabled="fundBusy || !fundUsd || fundUsd < 2.5"
          @click="fundShieldPrivately"
        >
          {{ fundBusy ? 'Working…' : fundAutoDeliver ? 'Fund Privately' : 'Deposit to Pool' }}
        </button>
      </div>

      <label class="mode-toggle">
        <input v-model="fundAutoDeliver" type="checkbox" />
        <span>Deliver right away (faster, 1 step)</span>
      </label>

      <p v-if="fundCorrelationTip" class="privacy-warn">
        <MIcon name="info" :size="14" /> {{ fundCorrelationTip }}
      </p>

      <p v-if="fundStage" class="ok"><MIcon name="hourglass_top" :size="15" /> {{ fundStage }}</p>
      <p class="tip">
        <MIcon name="schedule" :size="14" /> Fee: 0% deposit · 0.35% + ~$0.38 USDC relayer withdrawal. Only USDC needed (get SOL gas inside Janus at 0 SOL).
      </p>

      <dl class="pool">
        <div>
          <dt>USDC Pool</dt>
          <dd class="mono"><TokenIcon symbol="USDC" :size="16" />{{ fmt(usdcSet) }}</dd>
        </div>
        <div>
          <dt>SOL Pool</dt>
          <dd class="mono"><TokenIcon symbol="SOL" :size="16" />{{ fmt(solSet) }}</dd>
        </div>
      </dl>

      <details class="alt-fund">
        <summary>Or fund manually with your Shield address</summary>
        <div class="alt-body">
          <span v-if="activeSession" class="mono">
            Shield:
            <button type="button" class="addr mono" @click="copyShield">
              {{ shortAddress(activeSession.pubkey, 6) }}
              <MIcon :name="copied ? 'check' : 'content_copy'" :size="14" />
            </button>
            <button type="button" class="linkish" @click="openGasRefill">Get SOL Gas</button>
          </span>
          <button v-else type="button" class="linkish" @click="tab = 'unlock'">Unlock Your Shield first</button>
        </div>
      </details>
      <p class="fine">Pool size = deposits you're hidden among. <NuxtLink to="/proof" @click="emit('close')">See the proof</NuxtLink></p>
    </section>

    <!-- Withdraw -->
    <section v-else class="pane">
      <div v-if="activeSession && phoenixCrossUsd >= 1" class="phx-box">
        <div class="phx-copy">
          <strong>${{ phoenixCrossUsd.toFixed(2) }} USDC on Phoenix</strong>
          <span>Move Phoenix balance back to your private wallet (~0.19% instant fee).</span>
        </div>
        <button type="button" class="soft phx-btn" :disabled="phoenixBusy" @click="pullFromPhoenix">
          {{ phoenixBusy ? 'Moving…' : 'Move to Wallet' }}
        </button>
      </div>

      <div class="mode-pills" role="group" aria-label="Cash out route">
        <button type="button" :class="{ on: exitMode === 'privacy_cash' }" @click="exitMode = 'privacy_cash'">
          Private Cash Out
        </button>
        <button type="button" :class="{ on: exitMode === 'direct' }" @click="exitMode = 'direct'">
          Send to Fresh Wallet
        </button>
      </div>

      <template v-if="exitMode === 'direct'">
        <p class="lead">Send your Shield balance to a fresh address that has never touched your wallet. Janus checks the link first.</p>
        <input v-model="exitRecipient" type="text" class="pin mono" placeholder="Fresh Solana address" @input="exitOk = false" />
        <button type="button" class="soft cta" :disabled="busy || !exitRecipient.trim()" @click="checkExit">
          {{ busy ? 'Checking…' : exitOk ? 'Address Verified. Re-Check' : 'Check Address' }}
        </button>
        <p v-if="exitOk" class="ok"><MIcon name="check_circle" :size="16" fill /> Not linked to your wallet. Safe to withdraw to.</p>

        <div v-if="exitOk && activeSession" class="send-box">
          <div class="asset-pills">
            <button type="button" :class="{ on: exitAsset === 'USDC' }" @click="exitAsset = 'USDC'; exitAmount = null">
              <TokenIcon symbol="USDC" :size="15" /> USDC
            </button>
            <button type="button" :class="{ on: exitAsset === 'SOL' }" @click="exitAsset = 'SOL'; exitAmount = null">
              <TokenIcon symbol="SOL" :size="15" /> SOL
            </button>
            <span class="avail-chip mono">Avail: {{ maxExitAmount.toFixed(exitAsset === 'USDC' ? 2 : 4) }}</span>
          </div>
          <div class="amt-row">
            <input
              v-model.number="exitAmount"
              type="number"
              min="0"
              step="any"
              class="pin mono"
              :placeholder="`Amount in ${exitAsset}`"
            />
            <button type="button" class="soft max-btn" @click="setMaxExit">Max</button>
          </div>
          <p class="fine">
            {{ exitAsset === 'USDC' ? 'Network cost: ~0.002 SOL if creating the receiver USDC account, or ~0.00001 SOL.' : 'Network cost: ~0.00001 SOL.' }}
          </p>
          <button
            type="button"
            class="btn-primary cta"
            :disabled="withdrawing || !exitAmount || exitAmount <= 0"
            @click="executeWithdraw"
          >
            {{ withdrawing ? 'Sending Transaction…' : `Withdraw ${exitAsset}` }}
          </button>
        </div>
        <p v-else-if="exitOk && !activeSession" class="fine">
          <button type="button" class="linkish" @click="tab = 'unlock'">Unlock Your Shield</button> to sign this transfer.
        </p>
      </template>

      <template v-else>
        <p class="lead">
          Cash out USDC privately through <PrivacyCashMark :size="16" with-name /> to any wallet (even your main wallet) with zero on-chain trail.
        </p>
        <input v-model="exitRecipient" type="text" class="pin mono" placeholder="Destination Solana address" />
        <div v-for="note in pendingShieldNotes" :key="note.commitment" class="phx-box note-card">
          <div class="phx-copy">
            <strong>
              ${{ (Number(note.amountMicro) / 1_000_000).toFixed(2) }}
              {{ note.unconfirmed ? 'USDC cash-out unconfirmed (saved)' : 'USDC cash-out ready' }}
            </strong>
            <span v-if="note.unconfirmed">
              Relay timed out or errored before confirming. If it landed on-chain, click Finish once indexed.
              <button type="button" class="linkish" @click="dismissPendingNote(note, 'shield')">Dismiss</button>
            </span>
            <span v-else>Holding in pool for privacy · Click below to send to the destination above.</span>
          </div>
          <button
            type="button"
            class="btn-primary phx-btn"
            :disabled="withdrawing || !exitRecipient.trim()"
            @click="deliverPendingShieldNote(note)"
          >
            {{ withdrawing ? 'Finishing…' : 'Finish Cash Out' }}
          </button>
        </div>
        <div v-if="pendingShieldNotes.length || pendingRootNotes.length || activeSession" class="backup-bar">
          <span class="fine">Keep an encrypted-note JSON copy before clearing storage:</span>
          <div class="backup-btns">
            <button type="button" class="soft mini-act" @click="exportNotesBackup('shield')">Export Encrypted Backup</button>
            <button type="button" class="soft mini-act" @click="triggerImportBackup">Import Backup</button>
          </div>
        </div>
        <div v-if="activeSession" class="send-box">
          <div class="asset-pills">
            <button type="button" class="on"><TokenIcon symbol="USDC" :size="15" /> USDC</button>
            <span class="avail-chip mono">Avail: ${{ maxExitAmount.toFixed(2) }}</span>
          </div>
          <div class="fund-presets">
            <button
              v-for="amt in FUND_PRESETS"
              :key="amt"
              type="button"
              :class="{ on: Number(exitAmount) === amt }"
              @click="exitAmount = amt"
            >
              <span>${{ amt }}</span>
              <small>Bucket</small>
            </button>
          </div>
          <div class="amt-row">
            <input
              v-model.number="exitAmount"
              type="number"
              min="2.5"
              step="any"
              class="pin mono"
              placeholder="Amount in USDC ($2.50 min)"
            />
            <button type="button" class="soft max-btn" @click="exitAmount = Math.floor((vaultBalances?.usdc ?? 0) * 100) / 100">Max</button>
          </div>
          <label class="mode-toggle">
            <input v-model="exitAutoDeliver" type="checkbox" />
            <span>Deliver right away (faster, 1 step)</span>
          </label>
          <p v-if="exitCorrelationTip" class="privacy-warn">
            <MIcon name="info" :size="14" /> {{ exitCorrelationTip }}
          </p>
          <p v-if="exitStage" class="ok"><MIcon name="hourglass_top" :size="15" /> {{ exitStage }}</p>
          <p class="fine">Pool fee: 0.35% + ~$0.38 USDC · zero main-wallet signature required.</p>
          <button
            type="button"
            class="btn-primary cta"
            :disabled="withdrawing || !exitAmount || exitAmount < 2.5 || (exitAutoDeliver && !exitRecipient.trim())"
            @click="executePrivateCashOut"
          >
            {{ withdrawing ? 'Cashing Out…' : exitAutoDeliver ? 'Cash Out Privately' : 'Start Private Cash Out' }}
          </button>
        </div>
        <p v-else class="fine">
          <button type="button" class="linkish" @click="tab = 'unlock'">Unlock Your Shield</button> to sign this private exit.
        </p>
      </template>
    </section>

    <input ref="backupInput" type="file" accept="application/json" hidden @change="handleImportBackupFile" />
    <p v-if="errorMsg" class="err">{{ errorMsg }}</p>
    <p class="fine modal-foot">
      <button type="button" class="linkish" @click="emit('close'); feesModalOpen = true">See fees &amp; steps</button>
    </p>
  </UiModal>
</template>

<style scoped>
.ttl-icon {
  color: #a78bfa;
}
.tabs {
  display: flex;
  gap: 4px;
  padding: 4px;
  border-radius: 12px;
  background: rgb(255 255 255 / 0.04);
}
.tabs button {
  flex: 1;
  height: 34px;
  border: 0;
  border-radius: 9px;
  background: none;
  color: var(--jn-text-muted);
  font-weight: 600;
  font-size: 13px;
  cursor: pointer;
}
.tabs button.on {
  background: rgb(139 92 246 / 0.2);
  color: var(--jn-text);
}
.pane {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.lead {
  margin: 0;
  font-size: 14px;
  line-height: 1.5;
  color: var(--jn-text-muted);
}
.pin-row {
  position: relative;
}
.pin {
  width: 100%;
  height: 46px;
  padding: 0 44px 0 14px;
  border-radius: 12px;
  border: 1px solid transparent;
  background: rgb(255 255 255 / 0.05);
  color: var(--jn-text);
  font-size: 15px;
}
.pin:focus {
  outline: none;
  border-color: rgb(139 92 246 / 0.55);
}
.eye {
  position: absolute;
  right: 6px;
  top: 6px;
  width: 34px;
  height: 34px;
  border: 0;
  border-radius: 8px;
  background: none;
  color: var(--jn-text-subtle);
  cursor: pointer;
}
.cta {
  height: 44px;
  border-radius: 12px;
  font-weight: 700;
}
.fine,
.tip {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.fine a {
  color: #c4b5fd;
}
.stash {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 16px;
  border-radius: 14px;
  background: radial-gradient(120% 120% at 100% 0%, rgb(124 58 237 / 0.22), transparent 60%), rgb(255 255 255 / 0.03);
}
.stash-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: #c4b5fd;
}
.stash strong {
  font-size: 30px;
  letter-spacing: -0.02em;
}
.stash-gas {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.row-btns {
  display: flex;
  gap: 8px;
}
.row-btns > * {
  flex: 1;
  height: 40px;
  border-radius: 11px;
}
.soft {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border: 0;
  background: rgb(255 255 255 / 0.06);
  color: var(--jn-text);
  font-weight: 600;
  cursor: pointer;
}
.soft:hover {
  background: rgb(139 92 246 / 0.16);
}
.steps {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: 14px;
  line-height: 1.5;
}
.steps li {
  display: flex;
  gap: 10px;
  align-items: flex-start;
}
.steps a {
  color: #c4b5fd;
  font-weight: 600;
  text-decoration: none;
  display: inline-flex;
  align-items: center;
  gap: 2px;
}
.n {
  flex-shrink: 0;
  width: 22px;
  height: 22px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  font-size: 12px;
  font-weight: 700;
  background: rgb(139 92 246 / 0.2);
  color: #c4b5fd;
}
.addr {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-left: 4px;
  padding: 2px 8px;
  border: 0;
  border-radius: 8px;
  background: rgb(255 255 255 / 0.07);
  color: var(--jn-text);
  font-size: 12.5px;
  cursor: pointer;
}
.linkish {
  border: 0;
  background: none;
  padding: 0;
  color: #c4b5fd;
  font: inherit;
  cursor: pointer;
  text-decoration: underline;
}
.pool {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin: 0;
}
.pool div {
  padding: 10px 12px;
  border-radius: 12px;
  background: rgb(255 255 255 / 0.04);
}
.pool dt {
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.pool dd {
  margin: 4px 0 0;
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
}
.ok {
  margin: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  color: #4ade80;
  font-size: 13px;
}
.err {
  margin: 0;
  font-size: 13px;
  color: #f87171;
}
.phx-box {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 11px 12px;
  border-radius: 12px;
  background: rgb(139 92 246 / 0.12);
}
.phx-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-size: 12.5px;
}
.phx-copy strong {
  color: var(--jn-text);
}
.phx-copy span {
  color: var(--jn-text-muted);
}
.phx-btn {
  padding: 8px 12px;
  border-radius: 10px;
  font-size: 12.5px;
  white-space: nowrap;
}
.send-box {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 6px;
  border-top: 1px solid rgb(255 255 255 / 0.08);
}
.asset-pills {
  display: flex;
  align-items: center;
  gap: 6px;
}
.asset-pills button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 32px;
  padding: 0 12px;
  border-radius: 9px;
  font-size: 13px;
  font-weight: 600;
}
.asset-pills button.on {
  background: rgb(139 92 246 / 0.24);
  border-color: var(--jn-brand);
}
.avail-chip {
  margin-left: auto;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.amt-row {
  display: flex;
  gap: 8px;
}
.max-btn {
  padding: 0 14px;
  border-radius: 12px;
  font-size: 13px;
}
.gas-box {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: 14px;
  background: rgb(139 92 246 / 0.1);
}
.gas-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 13px;
}
.gas-badge {
  padding: 2px 8px;
  border-radius: 999px;
  background: rgb(74 222 128 / 0.16);
  color: #4ade80;
  font-size: 11px;
  font-weight: 600;
}
.gas-badge-muted {
  padding: 2px 8px;
  border-radius: 999px;
  background: rgb(255 255 255 / 0.08);
  color: var(--jn-text-muted);
  font-size: 11px;
  font-weight: 600;
}
.gas-presets {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
}
.fund-presets {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 6px;
}
.fund-presets button,
.gas-presets button {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  padding: 8px 6px;
  border: 0;
  border-radius: 10px;
  background: rgb(255 255 255 / 0.06);
  color: var(--jn-text);
  font-weight: 700;
  font-size: 13px;
  cursor: pointer;
}
.fund-presets button small,
.gas-presets button small {
  font-weight: 500;
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.fund-presets button.on,
.gas-presets button.on {
  background: rgb(139 92 246 / 0.28);
  color: #fff;
}
.gas-go {
  padding: 0 14px;
  border-radius: 12px;
  font-size: 13px;
  font-weight: 700;
  white-space: nowrap;
}
.modal-foot {
  justify-content: center;
  padding-top: 2px;
}
.mode-toggle {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  color: var(--jn-text-muted);
  cursor: pointer;
}
.mode-toggle input {
  accent-color: #8b5cf6;
}
.alt-fund {
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.alt-fund summary {
  cursor: pointer;
  color: var(--jn-text-muted);
}
.alt-body {
  padding-top: 8px;
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.mode-pills {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
}
.mode-pills button {
  height: 34px;
  border: 0;
  border-radius: 10px;
  background: rgb(255 255 255 / 0.05);
  color: var(--jn-text-muted);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
}
.mode-pills button.on {
  background: rgb(139 92 246 / 0.24);
  color: #fff;
}
.note-card {
  border: 1px solid rgb(74 222 128 / 0.28);
  background: rgb(74 222 128 / 0.08);
}
.backup-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 10px;
  background: rgb(255 255 255 / 0.03);
}
.backup-btns {
  display: flex;
  gap: 6px;
}
.mini-act {
  padding: 5px 10px;
  border-radius: 8px;
  font-size: 11.5px;
}
.pin-opt-link {
  align-self: center;
  font-size: 12.5px;
}
.privacy-warn {
  margin: 0;
  display: flex;
  align-items: flex-start;
  gap: 6px;
  padding: 8px 10px;
  border-radius: 10px;
  background: rgb(251 191 36 / 0.1);
  border: 1px solid rgb(251 191 36 / 0.25);
  color: #fde68a;
  font-size: 12px;
  line-height: 1.4;
}
</style>
