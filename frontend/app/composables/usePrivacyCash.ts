import type { CircuitSignals } from 'snarkjs';
import type { ProverResponse } from '../workers/prover.worker';

export const BN254_FIELD_SIZE =
  21888242871839275222246405745257275088548364400416034343698204186575808495617n;

export const STANDARD_BUCKETS_USDC = [25, 50, 100, 500] as const;
export const RECOMMENDED_SOL_GAS_PROVISION = 0.05;
export const PRIVACY_CASH_SIGN_MESSAGE = 'Privacy Money account sign in';

export interface WithdrawalStep {
  inputs: bigint[];
  grossAmount: bigint;
  isPartial: boolean;
}

export interface WithdrawalPlan {
  totalAvailable: bigint;
  requestedAmount: bigint;
  steps: WithdrawalStep[];
  requiresConsolidation: boolean;
  shortfall: bigint;
}

/**
 * Generates a 248-bit cryptographically secure blinding factor strictly below BN254 `FIELD_SIZE`,
 * replacing the stock SDK's weak ~30-bit `Math.random()` blinding.
 */
export function generateCsprngBlinding(): bigint {
  const buf = new Uint8Array(31); // 248 bits < BN254 Fr (~254 bits)
  globalThis.crypto.getRandomValues(buf);
  let val = 0n;
  for (const byte of buf) {
    val = (val << 8n) | BigInt(byte);
  }
  return val % BN254_FIELD_SIZE;
}

/**
 * Generates a 96-bit CSPRNG UTXO output blinding (<= 29 decimal digits). Two AES-GCM V2
 * encrypted outputs with 96-bit blindings keep `transact_spl` deposit V0 txs comfortably under
 * Solana's 1,232-byte MTU limit (2^66x more entropy than stock `Math.random()`).
 */
export function generateMtuSafeUtxoBlinding(): bigint {
  const buf = new Uint8Array(12); // 96 bits (max 29 decimal digits)
  globalThis.crypto.getRandomValues(buf);
  let val = 0n;
  for (const byte of buf) {
    val = (val << 8n) | BigInt(byte);
  }
  return val;
}

/**
 * Explicitly decomposes a withdrawal across Privacy Cash's 2-in-1-out JoinSplit limit so
 * holdings split over >2 UTXOs NEVER get silently truncated (`isPartial: true`).
 */
export function planUtxoWithdrawals(
  unspentAmounts: bigint[],
  requestedAmount: bigint,
): WithdrawalPlan {
  if (requestedAmount <= 0n) {
    return {
      totalAvailable: unspentAmounts.reduce((a, b) => a + b, 0n),
      requestedAmount,
      steps: [],
      requiresConsolidation: false,
      shortfall: 0n,
    };
  }

  const sorted = [...unspentAmounts].filter((a) => a > 0n).sort((a, b) => (a > b ? -1 : a < b ? 1 : 0));
  const totalAvailable = sorted.reduce((a, b) => a + b, 0n);

  if (sorted.length === 0) {
    return {
      totalAvailable: 0n,
      requestedAmount,
      steps: [],
      requiresConsolidation: false,
      shortfall: requestedAmount,
    };
  }

  let remaining = requestedAmount;
  const steps: WithdrawalStep[] = [];
  let cursor = 0;

  while (remaining > 0n && cursor < sorted.length) {
    const first = sorted[cursor]!;
    const second = cursor + 1 < sorted.length ? sorted[cursor + 1]! : 0n;
    const inputs = second > 0n ? [first, second] : [first];
    cursor += inputs.length;

    const capacity = inputs.reduce((a, b) => a + b, 0n);
    const stepGross = capacity >= remaining ? remaining : capacity;
    remaining -= stepGross;

    steps.push({
      inputs,
      grossAmount: stepGross,
      isPartial: remaining > 0n,
    });
  }

  return {
    totalAvailable,
    requestedAmount,
    steps,
    requiresConsolidation: steps.length > 1,
    shortfall: remaining,
  };
}

export function checkpointStartOffset(pubkey: string, token: string, nextIndex: number): void {
  if (typeof window === 'undefined' || !window.localStorage) return;
  try {
    window.localStorage.setItem(`janus:utxo_offset:${pubkey}:${token}`, String(nextIndex));
  } catch {
    // Ignore storage quota issues.
  }
}

export function readStartOffset(pubkey: string, token: string): number {
  if (typeof window === 'undefined' || !window.localStorage) return 0;
  try {
    const raw = window.localStorage.getItem(`janus:utxo_offset:${pubkey}:${token}`);
    const parsed = raw ? Number(raw) : 0;
    return Number.isFinite(parsed) && parsed > 0 ? parsed : 0;
  } catch {
    return 0;
  }
}

export async function proveInWorker(
  witnessInput: CircuitSignals,
  timeoutMs = 30_000,
): Promise<ProverResponse> {
  if (typeof Worker === 'undefined') {
    throw new Error('WebWorker proving is only available in browser environments');
  }
  const worker = new Worker(new URL('../workers/prover.worker.ts', import.meta.url), {
    type: 'module',
  });
  const id = `prove-${Date.now()}-${Math.random().toString(16).slice(2, 8)}`;

  return new Promise<ProverResponse>((resolve, reject) => {
    const timer = setTimeout(() => {
      worker.terminate();
      reject(new Error(`Groth16 prover timed out after ${timeoutMs}ms`));
    }, timeoutMs);

    worker.onmessage = (ev: MessageEvent<ProverResponse>) => {
      if (ev.data.id !== id) return;
      clearTimeout(timer);
      worker.terminate();
      if (!ev.data.ok) {
        reject(new Error(ev.data.error || 'Unknown Groth16 proving error'));
        return;
      }
      resolve(ev.data);
    };

    worker.onerror = (err) => {
      clearTimeout(timer);
      worker.terminate();
      reject(new Error(err.message || 'Groth16 prover worker crashed'));
    };

    worker.postMessage({ id, type: 'fullProve', witnessInput });
  });
}

export function usePrivacyCash() {
  async function deriveUtxoEncryptionKey(
    signMessage: (msg: Uint8Array) => Promise<Uint8Array>,
  ): Promise<string> {
    const sig = await signMessage(new TextEncoder().encode(PRIVACY_CASH_SIGN_MESSAGE));
    const buf = sig.buffer.slice(sig.byteOffset, sig.byteOffset + sig.byteLength) as ArrayBuffer;
    const digest = await globalThis.crypto.subtle.digest('SHA-256', buf);
    return Array.from(new Uint8Array(digest))
      .map((b) => b.toString(16).padStart(2, '0'))
      .join('');
  }

  return {
    STANDARD_BUCKETS_USDC,
    RECOMMENDED_SOL_GAS_PROVISION,
    generateCsprngBlinding,
    generateMtuSafeUtxoBlinding,
    planUtxoWithdrawals,
    checkpointStartOffset,
    readStartOffset,
    deriveUtxoEncryptionKey,
    proveInWorker,
  };
}
