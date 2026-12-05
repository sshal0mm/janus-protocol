import { Keypair, PublicKey } from '@solana/web3.js';
import { shallowRef } from 'vue';

export interface ActiveGhostSession {
  index: number;
  domain: string;
  cluster: string;
  pubkey: string;
  keypair: Keypair;
  viewingKeyHex: string;
  derivedAtUnix: number;
}

const activeSession = shallowRef<ActiveGhostSession | null>(null);

function enc(s: string): Uint8Array {
  return new TextEncoder().encode(s);
}

function toHex(bytes: Uint8Array): string {
  return Array.from(bytes)
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

function toArrayBuffer(u8: Uint8Array): ArrayBuffer {
  return u8.buffer.slice(u8.byteOffset, u8.byteOffset + u8.byteLength) as ArrayBuffer;
}

/**
 * Builds an explicit domain- and cluster-bound message for 2-factor Ghost_N derivation.
 */
export function buildDomainDerivationMessage(
  domain: string,
  cluster: string,
  sessionIndex: number,
): Uint8Array {
  const cleanDomain = domain.trim().toLowerCase();
  const payload = [
    'Janus Incognito Session Key Derivation v2',
    `Domain: ${cleanDomain}`,
    `Cluster: ${cluster.trim()}`,
    `Session Index: ${sessionIndex}`,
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
 * 2-Factor Ghost_N keypair derivation: requires BOTH wallet signature bytes AND user Session PIN.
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
 * Derives a domain-separated 32-byte Viewing Key that mathematically cannot derive spend keys.
 */
export async function deriveViewingKeyBytes(
  signatureBytes: Uint8Array,
  sessionPin: string,
  scopeId: string,
  domain = 'janus.app',
  sessionIndex = 0,
): Promise<Uint8Array> {
  if (signatureBytes.length < 32) {
    throw new Error('Expected Ed25519 signature of at least 32 bytes');
  }
  const pinKey = await stretchPinWithPbkdf2(sessionPin, domain, sessionIndex);
  const combined = new Uint8Array(signatureBytes.length + pinKey.length);
  combined.set(signatureBytes, 0);
  combined.set(pinKey, signatureBytes.length);

  return hkdfExpand32(
    combined,
    'janus:v2:viewing-key-salt',
    `janus:v2:viewing-key:${domain.trim().toLowerCase()}:${sessionIndex}:${scopeId.trim()}`,
  );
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
  function setActiveSession(session: ActiveGhostSession | null) {
    activeSession.value = session;
  }

  function clearActiveSession() {
    activeSession.value = null;
  }

  async function deriveAndActivate(opts: {
    signMessage: (msg: Uint8Array) => Promise<Uint8Array>;
    sessionPin: string;
    sessionIndex: number;
    domain?: string;
    cluster?: string;
  }): Promise<ActiveGhostSession> {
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
    );

    const sess: ActiveGhostSession = {
      index: opts.sessionIndex,
      domain,
      cluster,
      pubkey: keypair.publicKey.toBase58(),
      keypair,
      viewingKeyHex: toHex(vkBytes),
      derivedAtUnix: Math.floor(Date.now() / 1000),
    };
    activeSession.value = sess;
    return sess;
  }

  return {
    activeSession,
    setActiveSession,
    clearActiveSession,
    deriveAndActivate,
    buildDomainDerivationMessage,
    deriveSessionKeypair,
    deriveViewingKeyBytes,
    validateExitTarget,
    formatMicroUsd,
    shortAddress,
  };
}
