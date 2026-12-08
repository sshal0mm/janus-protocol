import type { Keypair } from '@solana/web3.js';
import { ref, shallowRef } from 'vue';

/**
 * Wallet + Shield state with no crypto attached. The nav, the app shell and the onboarding flow
 * read only this, so `@solana/web3.js` and the noble libraries stay out of the entry bundle and
 * load with the first page or action that actually signs (useSessionKey / useSolanaWallet
 * import these same refs, so there is one source of truth).
 */

export interface ActiveJanusVault {
  index: number;
  domain: string;
  cluster: string;
  pubkey: string;
  keypair: Keypair;
  viewingKeyBytes: Uint8Array;
  viewingKeyHex: string;
  derivedAtUnix: number;
}

export interface VaultBalances {
  sol: number;
  usdc: number;
  solLamports: number;
  usdcMicro: number;
}

export type WalletProviderId = string;

export const activeSession = shallowRef<ActiveJanusVault | null>(null);
export const vaultBalances = ref<VaultBalances | null>(null);
export const connectedProvider = ref<WalletProviderId | null>(null);
export const connectedLabel = ref<string | null>(null);
export const rootPubkey = ref<string | null>(null);
export const connecting = ref(false);
export const walletError = ref<string | null>(null);
export const demoMode = ref(false);
export const demoPhxPositions = ref<any[]>([]);
export const demoPhxCrossUsd = ref(0);
export const demoPredPositions = ref<any[]>([]);

export function clearActiveSession() {
  if (activeSession.value) {
    try {
      activeSession.value.keypair.secretKey.fill(0);
      activeSession.value.viewingKeyBytes.fill(0);
    } catch {
      // Ignore read-only buffer edge cases.
    }
  }
  activeSession.value = null;
  vaultBalances.value = null;
  demoMode.value = false;
  demoPhxPositions.value = [];
  demoPhxCrossUsd.value = 0;
  demoPredPositions.value = [];
}

export async function refreshVaultBalances(
  fetcher: (wallet: string) => Promise<{ sol: number; usdc: number; sol_lamports: number; usdc_micro: number }>,
) {
  if (!activeSession.value) {
    vaultBalances.value = null;
    return null;
  }
  if (demoMode.value) {
    return vaultBalances.value;
  }
  try {
    const res = await fetcher(activeSession.value.pubkey);
    if (demoMode.value) return vaultBalances.value;
    vaultBalances.value = { sol: res.sol, usdc: res.usdc, solLamports: res.sol_lamports, usdcMicro: res.usdc_micro };
    return vaultBalances.value;
  } catch {
    return vaultBalances.value;
  }
}

export function shortAddress(pubkey: string | null | undefined, chars = 4): string {
  if (!pubkey) return '';
  if (pubkey.length <= chars * 2 + 3) return pubkey;
  return `${pubkey.slice(0, chars)}...${pubkey.slice(-chars)}`;
}
