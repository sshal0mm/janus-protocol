import { xchacha20poly1305 } from '@noble/ciphers/chacha.js';
import { ed25519 } from '@noble/curves/ed25519.js';
import { Keypair, PublicKey } from '@solana/web3.js';
import { ref, shallowRef } from 'vue';

export const VIEWING_KEY_SCHEMA = 'janus.viewing_key.v2.xchacha20poly1305';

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

export type ActiveGhostSession = ActiveJanusVault;

export interface VaultBalances {
  sol: number;
  usdc: number;
  solLamports: number;
  usdcMicro: number;
}

const activeSession = shallowRef<ActiveJanusVault | null>(null);
const vaultBalances = ref<VaultBalances | null>(null);

function enc(s: string): Uint8Array {
  return new TextEncoder().encode(s);
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

export function bytesToBase64(bytes: Uint8Array): string {
  if (typeof globalThis.Buffer !== 'undefined') {
    return globalThis.Buffer.from(bytes).toString('base64');
  }
  let bin = '';
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function toArrayBuffer(u8: Uint8Array): ArrayBuffer {
  return u8.buffer.slice(u8.byteOffset, u8.byteOffset + u8.byteLength) as ArrayBuffer;
}

/**
 * Builds an explicit domain- and cluster-bound message for 2-factor Janus Vault derivation.
 */
export function buildDomainDerivationMessage(
  domain: string,
  cluster: string,
  sessionIndex: number,
): Uint8Array {
  const cleanDomain = domain.trim().toLowerCase();
  const payload = [
    'Janus Shielded Vault Key Derivation v2',
    `Domain: ${cleanDomain}`,
    `Cluster: ${cluster.trim()}`,
    `Vault Index: ${sessionIndex}`,
    'Security: Requires BOTH your wallet signature AND your Session PIN to recover.',
  ].join('\n');
  return enc(payload);
}

async function stretchPinWithPbkdf2(
  sessionPin: string,
  domain: string,
  sessionIndex: number,
): Promise<Uint8Array> {
  const trimmed = sessionPin.trim();
  if (trimmed.length < 6) {
    throw new Error('Session PIN must be at least 6 characters to protect against signature phishing');
  }
  const baseKey = await globalThis.crypto.subtle.importKey(
    'raw',
    toArrayBuffer(enc(trimmed)),
    'PBKDF2',
    false,
    ['deriveBits'],
  );
  const salt = enc(`janus:v2:pin:${domain.trim().toLowerCase()}:${sessionIndex}`);
  const bits = await globalThis.crypto.subtle.deriveBits(
    {
      name: 'PBKDF2',
      hash: 'SHA-256',
      salt: toArrayBuffer(salt),
      iterations: 210_000,
    },
    baseKey,
    256,
  );
  return new Uint8Array(bits);
}

async function hkdfExpand32(ikm: Uint8Array, saltStr: string, infoStr: string): Promise<Uint8Array> {
  const hkdfKey = await globalThis.crypto.subtle.importKey(
    'raw',
    toArrayBuffer(ikm),
    'HKDF',
    false,
    ['deriveBits'],
  );
  const bits = await globalThis.crypto.subtle.deriveBits(
    {
      name: 'HKDF',
      hash: 'SHA-256',
      salt: toArrayBuffer(enc(saltStr)),
      info: toArrayBuffer(enc(infoStr)),
    },
    hkdfKey,
    256,
  );
  return new Uint8Array(bits);
}

/**
 * 2-Factor Janus Vault keypair derivation: requires BOTH wallet signature bytes AND user Session PIN.
 * A phished signature alone yields zero access to derived funds.
 */
export async function deriveSessionKeypair(
  signatureBytes: Uint8Array,
  sessionPin: string,
  domain: string,
  sessionIndex: number,
): Promise<Keypair> {
  if (signatureBytes.length < 32) {
    throw new Error('Expected Ed25519 signature of at least 32 bytes');
  }
  const pinKey = await stretchPinWithPbkdf2(sessionPin, domain, sessionIndex);
  const combined = new Uint8Array(signatureBytes.length + pinKey.length);
  combined.set(signatureBytes, 0);
  combined.set(pinKey, signatureBytes.length);

  const seed = await hkdfExpand32(
    combined,
    'janus:v2:ghost-seed-salt',
    `janus:v2:ghost-ed25519:${domain.trim().toLowerCase()}:${sessionIndex}`,
  );
  return Keypair.fromSeed(seed);
}

/**
 * Raw HKDF-SHA256 viewing-key expansion matching Rust `janus_core::derive_viewing_key` byte-for-byte.
 */
export async function deriveViewingKeyFromEntropy(
  masterEntropy: Uint8Array,
  cluster: string,
  sessionIndex: number,
  scopeId: string,
): Promise<Uint8Array> {
  if (masterEntropy.length < 16) {
    throw new Error('Master entropy must be at least 16 bytes');
  }
  return hkdfExpand32(
    masterEntropy,
    'janus-viewing-key-salt-v2',
    `janus:v2:viewing-key:${cluster}:${sessionIndex}:${scopeId.trim()}`,
  );
}

/**
 * Derives a domain-separated 32-byte Viewing Key that mathematically cannot derive spend keys,
 * aligned identically to `janus_core::derive_viewing_key`.
 */
export async function deriveViewingKeyBytes(
  signatureBytes: Uint8Array,
  sessionPin: string,
  scopeId: string,
  domain = 'janus.app',
  sessionIndex = 0,
  cluster = 'mainnet-beta',
): Promise<Uint8Array> {
  if (signatureBytes.length < 32) {
    throw new Error('Expected Ed25519 signature of at least 32 bytes');
  }
  const pinKey = await stretchPinWithPbkdf2(sessionPin, domain, sessionIndex);
  const combined = new Uint8Array(signatureBytes.length + pinKey.length);
  combined.set(signatureBytes, 0);
  combined.set(pinKey, signatureBytes.length);

  return deriveViewingKeyFromEntropy(combined, cluster, sessionIndex, scopeId);
}

/**
 * Builds and signs a real `janus.viewing_key.v2.xchacha20poly1305` encrypted compliance envelope
 * verifiable by Rust `/api/viewing-key/verify`.
 */
export async function buildAndSignViewingEnvelope(opts: {
  vault: ActiveJanusVault;
  rootWallet: string;
  exitRecipient: string;
  venue: string;
  depositedUsdcMicro: number;
  realizedPnlUsdcMicro: number;
  feesPaidUsdcMicro: number;
  netExitUsdcMicro: number;
  associationSetRootHex: string;
  txSignatures: string[];
  scopeId?: string;
  issuedAtUnix?: number;
}) {
  const scope = {
    cluster: opts.vault.cluster,
    session_index: opts.vault.index,
    scope_id: opts.scopeId || 'audit-2026',
  };
  const issuedAt = opts.issuedAtUnix ?? Math.floor(Date.now() / 1000);
  const rootHex = opts.associationSetRootHex || '0a'.repeat(32);

  const payload = {
    root_wallet: opts.rootWallet,
    session_wallet: opts.vault.pubkey,
    exit_recipient: opts.exitRecipient,
    venue: opts.venue,
    deposited_usdc: opts.depositedUsdcMicro,
    realized_pnl_usdc: opts.realizedPnlUsdcMicro,
    fees_paid_usdc: opts.feesPaidUsdcMicro,
    net_exit_usdc: opts.netExitUsdcMicro,
    association_set_root_hex: rootHex,
    tx_signatures: opts.txSignatures,
    issued_at_unix: issuedAt,
  };

  const aadStr = [
    VIEWING_KEY_SCHEMA,
    scope.cluster,
    scope.session_index,
    scope.scope_id,
    opts.vault.pubkey,
    rootHex,
    issuedAt,
  ].join('|');
  const aad = enc(aadStr);

  const nonce = new Uint8Array(24);
  globalThis.crypto.getRandomValues(nonce);

  const plaintext = enc(JSON.stringify(payload));
  const ciphertext = xchacha20poly1305(opts.vault.viewingKeyBytes, nonce, aad).encrypt(plaintext);

  const sep = enc('|');
  const digestInput = new Uint8Array(aad.length + 1 + nonce.length + 1 + ciphertext.length);
  let cursor = 0;
  digestInput.set(aad, cursor);
  cursor += aad.length;
  digestInput.set(sep, cursor);
  cursor += 1;
  digestInput.set(nonce, cursor);
  cursor += nonce.length;
  digestInput.set(sep, cursor);
  cursor += 1;
  digestInput.set(ciphertext, cursor);

  const commitmentBuf = await globalThis.crypto.subtle.digest('SHA-256', toArrayBuffer(digestInput));
  const commitment = new Uint8Array(commitmentBuf);

  const privSeed = opts.vault.keypair.secretKey.slice(0, 32);
  const sig = ed25519.sign(commitment, privSeed);

  return {
    schema: VIEWING_KEY_SCHEMA,
    scope,
    session_wallet: opts.vault.pubkey,
    association_set_root_hex: rootHex,
    nonce_b64: bytesToBase64(nonce),
    aad_b64: bytesToBase64(aad),
    ciphertext_b64: bytesToBase64(ciphertext),
    commitment_hash_hex: toHex(commitment),
    attestor_pubkey: opts.vault.pubkey,
    ed25519_signature_b64: bytesToBase64(sig),
    issued_at_unix: issuedAt,
  };
}

/**
 * Refuses direct exits back to the funding root wallet or any known clustered address.
 */
export function validateExitTarget(
  rootPubkey: string,
  recipientPubkey: string,
  knownCluster: string[] = [],
): void {
  const rootTrim = rootPubkey.trim();
  const destTrim = recipientPubkey.trim();
  let parsedDest: PublicKey;
  try {
    parsedDest = new PublicKey(destTrim);
  } catch {
    throw new Error('Invalid Solana exit recipient public key');
  }
  if (parsedDest.toBase58() === rootTrim) {
    throw new Error('Direct exit to root wallet forbidden: would create an immediate 1-hop link');
  }
  if (knownCluster.includes(parsedDest.toBase58())) {
    throw new Error('Exit target belongs to a wallet clustered with your root wallet');
  }
}

/**
 * Formats integer micro-USD (`1_000_000 == $1.00`) cleanly without precision errors.
 */
export function formatMicroUsd(micro: string | number | bigint): string {
  const raw = typeof micro === 'bigint' ? micro : BigInt(Math.round(Number(micro)));
  const neg = raw < 0n;
  const abs = neg ? -raw : raw;
  const dollars = Number(abs) / 1_000_000;
  const sign = neg ? '-' : '';
  if (dollars >= 1_000_000_000) {
    return `${sign}$${(dollars / 1_000_000_000).toFixed(2)}B`;
  }
  if (dollars >= 1_000_000) {
    return `${sign}$${(dollars / 1_000_000).toFixed(2)}M`;
  }
  if (dollars >= 10_000) {
    return `${sign}$${(dollars / 1_000).toFixed(1)}K`;
  }
  return `${sign}$${dollars.toFixed(2)}`;
}

export function shortAddress(pubkey: string | null | undefined, chars = 4): string {
  if (!pubkey) return '';
  if (pubkey.length <= chars * 2 + 3) return pubkey;
  return `${pubkey.slice(0, chars)}...${pubkey.slice(-chars)}`;
}

export function useSessionKey() {
  function setActiveSession(session: ActiveJanusVault | null) {
    activeSession.value = session;
    if (!session) vaultBalances.value = null;
  }

  function clearActiveSession() {
    activeSession.value = null;
    vaultBalances.value = null;
  }

  async function refreshVaultBalances(
    fetcher: (wallet: string) => Promise<{ sol: number; usdc: number; sol_lamports: number; usdc_micro: number }>,
  ) {
    if (!activeSession.value) {
      vaultBalances.value = null;
      return null;
    }
    try {
      const res = await fetcher(activeSession.value.pubkey);
      vaultBalances.value = {
        sol: res.sol,
        usdc: res.usdc,
        solLamports: res.sol_lamports,
        usdcMicro: res.usdc_micro,
      };
      return vaultBalances.value;
    } catch {
      return vaultBalances.value;
    }
  }

  async function deriveAndActivate(opts: {
    signMessage: (msg: Uint8Array) => Promise<Uint8Array>;
    sessionPin: string;
    sessionIndex: number;
    domain?: string;
    cluster?: string;
  }): Promise<ActiveJanusVault> {
    const domain =
      opts.domain ||
      (typeof window !== 'undefined' ? window.location.host || 'localhost' : 'localhost');
    const cluster = opts.cluster || 'mainnet-beta';
    const msg = buildDomainDerivationMessage(domain, cluster, opts.sessionIndex);
    const sig = await opts.signMessage(msg);
    const keypair = await deriveSessionKeypair(sig, opts.sessionPin, domain, opts.sessionIndex);
    const vkBytes = await deriveViewingKeyBytes(
      sig,
      opts.sessionPin,
      'audit-2026',
      domain,
      opts.sessionIndex,
      cluster,
    );

    const sess: ActiveJanusVault = {
      index: opts.sessionIndex,
      domain,
      cluster,
      pubkey: keypair.publicKey.toBase58(),
      keypair,
      viewingKeyBytes: vkBytes,
      viewingKeyHex: toHex(vkBytes),
      derivedAtUnix: Math.floor(Date.now() / 1000),
    };
    activeSession.value = sess;
    return sess;
  }

  return {
    activeSession,
    vaultBalances,
    setActiveSession,
    clearActiveSession,
    refreshVaultBalances,
    deriveAndActivate,
    buildDomainDerivationMessage,
    deriveSessionKeypair,
    deriveViewingKeyBytes,
    deriveViewingKeyFromEntropy,
    buildAndSignViewingEnvelope,
    validateExitTarget,
    formatMicroUsd,
    shortAddress,
  };
}
