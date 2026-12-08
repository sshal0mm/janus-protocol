import { getWallets } from '@wallet-standard/app';
import { Keypair, Transaction, VersionedTransaction } from '@solana/web3.js';
import {
  connectedLabel,
  connectedProvider,
  connecting,
  rootPubkey,
  walletError,
  type WalletProviderId,
} from './walletState';
import { getMagic, magicAccount, readMagicKey } from './useMagic';

/** Provider id for wallets created by Magic (email / Google sign-in). */
export const MAGIC_PROVIDER = 'magic';

export interface WalletOption {
  id: string;
  name: string;
  installed: boolean;
  installUrl: string;
  iconDataUrl?: string;
}

interface BrowserSolanaProvider {
  publicKey?: { toBase58(): string };
  connect(opts?: { onlyIfTrusted?: boolean }): Promise<{ publicKey?: { toBase58(): string } } | void>;
  disconnect?(): Promise<void>;
  on?(event: string, cb: (arg?: any) => void): void;
  off?(event: string, cb: (arg?: any) => void): void;
  removeListener?(event: string, cb: (arg?: any) => void): void;
  signMessage?(
    message: Uint8Array,
    encoding?: string,
  ): Promise<{ signature: Uint8Array } | Uint8Array>;
  signTransaction?<T extends Transaction | VersionedTransaction>(tx: T): Promise<T>;
}

/**
 * Known wallets. `logoUrl` is the wallet's own official icon from its site, used when the
 * extension is not installed or does not report a Wallet Standard icon. An installed
 * extension's own `icon` always wins (it is the authoritative mark).
 */
const KNOWN_WALLETS: { id: string; name: string; installUrl: string; logoUrl: string }[] = [
  { id: 'phantom', name: 'Phantom', installUrl: 'https://phantom.com/download', logoUrl: '/wallets/phantom.svg?v=official' },
  { id: 'solflare', name: 'Solflare', installUrl: 'https://solflare.com/download', logoUrl: '/wallets/solflare.svg?v=official' },
  { id: 'backpack', name: 'Backpack', installUrl: 'https://backpack.app/download', logoUrl: '/wallets/backpack.png?v=official' },
  { id: 'coinbase', name: 'Coinbase Wallet', installUrl: 'https://www.coinbase.com/wallet/downloads', logoUrl: '/wallets/coinbase.svg?v=official' },
  { id: 'jupiter', name: 'Jupiter Wallet', installUrl: 'https://jup.ag', logoUrl: '/wallets/jupiter.svg?v=official' },
];

/** Re-run `cb` whenever a Wallet Standard wallet registers (extensions often inject late). */
export function onWalletsChanged(cb: () => void): () => void {
  if (typeof window === 'undefined') return () => {};
  try {
    const api = getWallets();
    const offA = api.on('register', cb);
    const offB = api.on('unregister', cb);
    return () => {
      offA();
      offB();
    };
  } catch {
    return () => {};
  }
}

const LAST_WALLET_STORAGE_KEY = 'janus:last_wallet';


let activeCleanup: (() => void) | null = null;
let autoReconnectAttempted = false;

function getWindowSolanaProvider(id: string): BrowserSolanaProvider | null {
  if (typeof window === 'undefined') return null;
  const w = window as unknown as Record<string, any>;
  if (id === 'phantom') return w.phantom?.solana ?? (w.solana?.isPhantom ? w.solana : null);
  if (id === 'solflare') return w.solflare ?? null;
  if (id === 'backpack') return w.backpack?.solana ?? w.backpack ?? null;
  if (id === 'coinbase') return w.coinbaseSolana ?? w.phantom?.solana?.isCoinbaseWallet ? w.coinbaseSolana : null;
  if (id === 'jupiter') return w.jupiter ?? null;
  return null;
}

function getStandardWallets(): any[] {
  if (typeof window === 'undefined') return [];
  try {
    return getWallets()
      .get()
      .filter((wallet: any) =>
        wallet.chains?.some((c: string) => String(c).startsWith('solana:')) ||
        Boolean(wallet.features?.['solana:signTransaction']),
      );
  } catch {
    return [];
  }
}

function findStandardWalletById(id: string): any | null {
  const target = id.toLowerCase();
  return (
    getStandardWallets().find((w: any) => {
      const name = String(w.name || '').toLowerCase();
      return name === target || name.includes(target);
    }) ?? null
  );
}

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
 * ephemeral Janus Shield keypair. Supports `partialOnly` for World co-signed Lander submissions.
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

function detachProviderListeners() {
  if (activeCleanup) {
    activeCleanup();
    activeCleanup = null;
  }
}

function attachWindowProviderListeners(provider: BrowserSolanaProvider, onClearSession?: () => void) {
  detachProviderListeners();
  if (!provider.on) return;
  const handleAccountChanged = (newPk?: any) => {
    const next = typeof newPk?.toBase58 === 'function' ? newPk.toBase58() : null;
    rootPubkey.value = next;
    if (!next) {
      connectedProvider.value = null;
      connectedLabel.value = null;
    }
    onClearSession?.();
  };
  const handleDisconnect = () => {
    connectedProvider.value = null;
    connectedLabel.value = null;
    rootPubkey.value = null;
    onClearSession?.();
  };
  provider.on('accountChanged', handleAccountChanged);
  provider.on('disconnect', handleDisconnect);
  activeCleanup = () => {
    const off = provider.off || provider.removeListener;
    if (off) {
      off.call(provider, 'accountChanged', handleAccountChanged);
      off.call(provider, 'disconnect', handleDisconnect);
    }
  };
}

/** Short, plain wording for Magic failures (a closed window is not an error worth shouting). */
function magicErrorText(err: unknown): string {
  const msg = err instanceof Error ? err.message : String(err);
  if (/closed|cancel|user denied|rejected/i.test(msg)) return 'Sign-in was cancelled.';
  if (/not configured/i.test(msg)) return msg;
  return 'Sign-in failed. Please try again.';
}

export function useSolanaWallet() {
  // Capture the Magic key while in setup, so later async calls can use it.
  readMagicKey();

  function remember(id: string) {
    try {
      window.localStorage?.setItem(LAST_WALLET_STORAGE_KEY, id);
    } catch {
      /* ignore */
    }
  }

  /**
   * Sign in with email (Magic sends a one-time code in its own window) or Google (popup).
   * The resulting Magic wallet behaves like any other root wallet: it signs once to unlock
   * the Shield, and the Shield does the trading.
   */
  async function connectMagic(method: { email: string } | { google: true }): Promise<string> {
    walletError.value = null;
    connecting.value = true;
    try {
      const magic = await getMagic();
      if ('email' in method) await magic.auth.loginWithEmailOTP({ email: method.email, showUI: true });
      else await magic.oauth2.loginWithPopup({ provider: 'google' });
      const { address, label } = await magicAccount(magic);
      connectedProvider.value = MAGIC_PROVIDER;
      connectedLabel.value = label;
      rootPubkey.value = address;
      remember(MAGIC_PROVIDER);
      return address;
    } catch (err) {
      walletError.value = magicErrorText(err);
      throw err;
    } finally {
      connecting.value = false;
    }
  }

  function detectWalletOptions(): WalletOption[] {
    const std = getStandardWallets();
    const map = new Map<string, WalletOption>();

    for (const kw of KNOWN_WALLETS) {
      const stdMatch = std.find((s: any) => String(s.name || '').toLowerCase().includes(kw.id));
      const winMatch = getWindowSolanaProvider(kw.id);
      map.set(kw.id, {
        id: kw.id,
        name: stdMatch?.name || kw.name,
        installed: Boolean(stdMatch || winMatch),
        installUrl: kw.installUrl,
        iconDataUrl: stdMatch?.icon || kw.logoUrl,
      });
    }

    for (const s of std) {
      const slug = String(s.name || 'wallet').toLowerCase().replace(/[^a-z0-9]+/g, '-');
      const alreadyKnown = Array.from(map.values()).some(
        (v) => v.name.toLowerCase() === String(s.name || '').toLowerCase() || slug.includes(v.id),
      );
      if (!alreadyKnown && s.name) {
        map.set(slug, {
          id: slug,
          name: s.name,
          installed: true,
          installUrl: 'https://solana.com/ecosystem/explore?categories=wallet',
          iconDataUrl: s.icon,
        });
      }
    }

    return Array.from(map.values()).sort((a, b) => Number(b.installed) - Number(a.installed));
  }

  async function connect(
    id: WalletProviderId,
    opts?: { onlyIfTrusted?: boolean; onSessionReset?: () => void },
  ): Promise<string> {
    walletError.value = null;
    if (id === MAGIC_PROVIDER) {
      // Only silent restore goes through here; sign-in itself is connectMagic().
      const magic = await getMagic();
      if (!(await magic.user.isLoggedIn())) throw new Error('Magic session expired');
      const { address, label } = await magicAccount(magic);
      connectedProvider.value = MAGIC_PROVIDER;
      connectedLabel.value = label;
      rootPubkey.value = address;
      return address;
    }
    const winProvider = getWindowSolanaProvider(id);
    const stdWallet = findStandardWalletById(id);

    if (!winProvider && !stdWallet) {
      const msg = `${id} wallet extension was not detected`;
      walletError.value = msg;
      throw new Error(msg);
    }

    connecting.value = true;
    try {
      let pk: string | undefined;
      let displayName = KNOWN_WALLETS.find((w) => w.id === id)?.name || id;

      if (winProvider) {
        const res = await winProvider.connect(
          opts?.onlyIfTrusted ? { onlyIfTrusted: true } : undefined,
        );
        pk =
          (res && typeof res === 'object' && 'publicKey' in res && res.publicKey?.toBase58()) ||
          winProvider.publicKey?.toBase58();
        attachWindowProviderListeners(winProvider, opts?.onSessionReset);
      } else if (stdWallet) {
        displayName = stdWallet.name || displayName;
        const connFeature = stdWallet.features?.['standard:connect'];
        const res = await connFeature?.connect(
          opts?.onlyIfTrusted ? { silent: true } : undefined,
        );
        const acct = res?.accounts?.[0] || stdWallet.accounts?.[0];
        pk = acct?.address;
      }

      if (!pk) {
        throw new Error(`Wallet ${displayName} did not return a public key`);
      }

      connectedProvider.value = id;
      connectedLabel.value = displayName;
      rootPubkey.value = pk;
      if (typeof window !== 'undefined' && window.localStorage) {
        try {
          window.localStorage.setItem(LAST_WALLET_STORAGE_KEY, id);
        } catch {
          // Ignore storage quota issues.
        }
      }
      return pk;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (!opts?.onlyIfTrusted) {
        walletError.value = msg;
      }
      throw err;
    } finally {
      connecting.value = false;
    }
  }

  async function tryAutoReconnect(onSessionReset?: () => void) {
    if (autoReconnectAttempted || rootPubkey.value || typeof window === 'undefined') return;
    autoReconnectAttempted = true;
    try {
      const saved = window.localStorage?.getItem(LAST_WALLET_STORAGE_KEY);
      if (!saved) return;
      await connect(saved, { onlyIfTrusted: true, onSessionReset });
    } catch {
      // Wallet extension locked or not trusted yet — stay cleanly disconnected.
    }
  }

  async function disconnect() {
    detachProviderListeners();
    if (connectedProvider.value === MAGIC_PROVIDER) {
      try {
        await (await getMagic()).user.logout();
      } catch {
        /* already signed out */
      }
    } else if (connectedProvider.value) {
      const winProvider = getWindowSolanaProvider(connectedProvider.value);
      const stdWallet = findStandardWalletById(connectedProvider.value);
      try {
        await winProvider?.disconnect?.();
        await stdWallet?.features?.['standard:disconnect']?.disconnect?.();
      } catch {
        // Ignore provider disconnect errors on cleanup.
      }
    }
    if (typeof window !== 'undefined' && window.localStorage) {
      try {
        window.localStorage.removeItem(LAST_WALLET_STORAGE_KEY);
      } catch {
        // Ignore storage errors.
      }
    }
    connectedProvider.value = null;
    connectedLabel.value = null;
    rootPubkey.value = null;
    walletError.value = null;
  }

  async function signMessage(message: Uint8Array): Promise<Uint8Array> {
    if (!connectedProvider.value) {
      throw new Error('Connect a root Solana wallet first');
    }
    if (connectedProvider.value === MAGIC_PROVIDER) {
      const sig = await (await getMagic()).solana.signMessage(message);
      return new Uint8Array(sig);
    }
    const winProvider = getWindowSolanaProvider(connectedProvider.value);
    if (winProvider?.signMessage) {
      const result = await winProvider.signMessage(message, 'utf8');
      if (result instanceof Uint8Array) return result;
      if (result && 'signature' in result) return new Uint8Array(result.signature);
      throw new Error('Unexpected wallet signMessage return shape');
    }

    const stdWallet = findStandardWalletById(connectedProvider.value);
    const feat = stdWallet?.features?.['solana:signMessage'];
    const acct = stdWallet?.accounts?.[0];
    if (feat && acct) {
      const out = await feat.signMessage({ account: acct, message });
      const first = Array.isArray(out) ? out[0] : out;
      if (first?.signature) return new Uint8Array(first.signature);
    }

    throw new Error(
      'Active wallet does not expose signMessage (Ledger hardware wallets cannot sign raw Privacy Cash messages)',
    );
  }

  async function signRootTransaction(base64Tx: string): Promise<string> {
    if (!connectedProvider.value) {
      throw new Error('Connect a root Solana wallet first');
    }
    const raw = base64ToBytes(base64Tx);
    const vtx = VersionedTransaction.deserialize(raw);
    if (connectedProvider.value === MAGIC_PROVIDER) {
      const { rawTransaction } = await (await getMagic()).solana.signTransaction(vtx);
      return bytesToBase64(new Uint8Array(rawTransaction));
    }
    const winProvider = getWindowSolanaProvider(connectedProvider.value);
    if (winProvider?.signTransaction) {
      const signed = await winProvider.signTransaction(vtx);
      return bytesToBase64(signed.serialize());
    }
    const stdWallet = findStandardWalletById(connectedProvider.value);
    const feat = stdWallet?.features?.['solana:signTransaction'];
    const acct = stdWallet?.accounts?.[0];
    if (feat && acct) {
      const res = await feat.signTransaction({
        account: acct,
        transaction: vtx.serialize(),
        chain: 'solana:mainnet',
      });
      const first = Array.isArray(res) ? res[0] : res;
      if (first?.signedTransaction) return bytesToBase64(new Uint8Array(first.signedTransaction));
    }
    throw new Error('Active wallet does not support signTransaction');
  }

  return {
    connectedProvider,
    connectedLabel,
    rootPubkey,
    connecting,
    walletError,
    detectWalletOptions,
    connect,
    connectMagic,
    tryAutoReconnect,
    disconnect,
    signMessage,
    signRootTransaction,
    signBase64TxWithKeypair,
  };
}
