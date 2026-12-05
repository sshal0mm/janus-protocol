import { Keypair, Transaction, VersionedTransaction } from '@solana/web3.js';
import { ref } from 'vue';

export type WalletProviderId = 'solflare' | 'phantom' | 'backpack';

interface BrowserSolanaProvider {
  isSolflare?: boolean;
  isPhantom?: boolean;
  isBackpack?: boolean;
  publicKey?: { toBase58(): string };
  connect(): Promise<{ publicKey?: { toBase58(): string } } | void>;
  disconnect?(): Promise<void>;
  signMessage?(
    message: Uint8Array,
    encoding?: string,
  ): Promise<{ signature: Uint8Array } | Uint8Array>;
  signTransaction?<T extends Transaction | VersionedTransaction>(tx: T): Promise<T>;
}

function getProvider(id: WalletProviderId): BrowserSolanaProvider | null {
  if (typeof window === 'undefined') return null;
  const w = window as unknown as Record<string, any>;
  if (id === 'solflare') return w.solflare ?? null;
  if (id === 'phantom') return w.phantom?.solana ?? (w.solana?.isPhantom ? w.solana : null);
  if (id === 'backpack') return w.backpack?.solana ?? w.backpack ?? null;
  return null;
}

const connectedProvider = ref<WalletProviderId | null>(null);
const rootPubkey = ref<string | null>(null);
const connecting = ref(false);
const walletError = ref<string | null>(null);

function base64ToBytes(b64: string): Uint8Array {
  if (typeof globalThis.Buffer !== 'undefined') {
    return new Uint8Array(globalThis.Buffer.from(b64, 'base64'));
  }
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

function bytesToBase64(bytes: Uint8Array): string {
  if (typeof globalThis.Buffer !== 'undefined') {
    return globalThis.Buffer.from(bytes).toString('base64');
  }
  let bin = '';
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

/**
 * Signs a base64-encoded Solana VersionedTransaction or Legacy Transaction with the active
 * ephemeral Janus Vault keypair. Supports `partialOnly` for World co-signed Lander submissions.
 */
export function signBase64TxWithKeypair(
  base64Tx: string,
  signer: Keypair,
  partialOnly: boolean,
): string {
  const raw = base64ToBytes(base64Tx);
  let vtx: VersionedTransaction | null = null;
  try {
    vtx = VersionedTransaction.deserialize(raw);
  } catch {
    vtx = null;
  }

  if (vtx) {
    vtx.sign([signer]);
    return bytesToBase64(vtx.serialize());
  }

  const legacy = Transaction.from(raw);
  if (partialOnly) {
    legacy.partialSign(signer);
  } else {
    legacy.sign(signer);
  }
  return bytesToBase64(legacy.serialize({ requireAllSignatures: !partialOnly }));
}

export function useSolanaWallet() {
  function detectAvailableWallets(): { id: WalletProviderId; label: string; installed: boolean }[] {
    return [
      { id: 'solflare', label: 'Solflare', installed: Boolean(getProvider('solflare')) },
      { id: 'phantom', label: 'Phantom', installed: Boolean(getProvider('phantom')) },
      { id: 'backpack', label: 'Backpack', installed: Boolean(getProvider('backpack')) },
    ];
  }

  async function connect(id: WalletProviderId): Promise<string> {
    walletError.value = null;
    const provider = getProvider(id);
    if (!provider) {
      const msg = `${id} extension not detected in this browser`;
      walletError.value = msg;
      throw new Error(msg);
    }
    connecting.value = true;
    try {
      const res = await provider.connect();
      const pk =
        (res && typeof res === 'object' && 'publicKey' in res && res.publicKey?.toBase58()) ||
        provider.publicKey?.toBase58();
      if (!pk) {
        throw new Error(`Wallet ${id} did not return a public key`);
      }
      connectedProvider.value = id;
      rootPubkey.value = pk;
      return pk;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      walletError.value = msg;
      throw err;
    } finally {
      connecting.value = false;
    }
  }

  async function disconnect() {
    if (connectedProvider.value) {
      const provider = getProvider(connectedProvider.value);
      try {
        await provider?.disconnect?.();
      } catch {
        // Ignore provider disconnect errors on cleanup.
      }
    }
    connectedProvider.value = null;
    rootPubkey.value = null;
    walletError.value = null;
  }

  async function signMessage(message: Uint8Array): Promise<Uint8Array> {
    if (!connectedProvider.value) {
      throw new Error('Connect a root Solana wallet first');
    }
    const provider = getProvider(connectedProvider.value);
    if (!provider?.signMessage) {
      throw new Error(
        'Active wallet does not expose signMessage (Ledger hardware wallets cannot sign raw Privacy Cash messages)',
      );
    }
    const result = await provider.signMessage(message, 'utf8');
    if (result instanceof Uint8Array) {
      return result;
    }
    if (result && 'signature' in result) {
      return new Uint8Array(result.signature);
    }
    throw new Error('Unexpected wallet signMessage return shape');
  }

  async function signRootTransaction(base64Tx: string): Promise<string> {
    if (!connectedProvider.value) {
      throw new Error('Connect a root Solana wallet first');
    }
    const provider = getProvider(connectedProvider.value);
    if (!provider?.signTransaction) {
      throw new Error('Active wallet does not support signTransaction');
    }
    const raw = base64ToBytes(base64Tx);
    const vtx = VersionedTransaction.deserialize(raw);
    const signed = await provider.signTransaction(vtx);
    return bytesToBase64(signed.serialize());
  }

  return {
    connectedProvider,
    rootPubkey,
    connecting,
    walletError,
    detectAvailableWallets,
    connect,
    disconnect,
    signMessage,
    signRootTransaction,
    signBase64TxWithKeypair,
  };
}
