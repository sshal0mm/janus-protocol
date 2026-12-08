import { xchacha20poly1305 } from '@noble/ciphers/chacha.js';
import { ed25519 } from '@noble/curves/ed25519.js';
import { Keypair, PublicKey, SystemProgram, TransactionInstruction } from '@solana/web3.js';
import {
  activeSession,
  clearActiveSession,
  refreshVaultBalances,
  shortAddress,
  vaultBalances,
  type ActiveJanusVault,
  type VaultBalances,
} from './walletState';

export const VIEWING_KEY_SCHEMA = 'janus.viewing_key.v2.xchacha20poly1305';
export const NOTES_BACKUP_SCHEMA = 'janus.notes_backup.v3.xchacha20poly1305';
export const JANUS_GUARD_PROGRAM_ID = 'JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf';

const USDC_MINT_ADDR = 'EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v';
const SPL_TOKEN_PROGRAM_ADDR = 'TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA';
const ASSOCIATED_TOKEN_PROGRAM_ADDR = 'ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL';
const SYSVAR_INSTRUCTIONS_ADDR = 'Sysvar1nstructions1111111111111111111111111';

export type ActiveGhostSession = ActiveJanusVault;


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

export function base64ToBytes(b64: string): Uint8Array {
  if (typeof globalThis.Buffer !== 'undefined') {
    return new Uint8Array(globalThis.Buffer.from(b64, 'base64'));
  }
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

function hex32ToBytes(hex: string, label: string): Uint8Array {
  const clean = hex.trim().replace(/^0x/i, '');
  if (!/^[0-9a-fA-F]{64}$/.test(clean)) {
    throw new Error(`${label} must be a 32-byte hex digest`);
  }
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) {
    out[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

export interface EncryptedNotesBackup {
  schema: typeof NOTES_BACKUP_SCHEMA;
  version: 3;
  scope: 'root' | 'shield';
  exportedAtUnix: number;
  nonce_b64: string;
  ciphertext_b64: string;
}

async function deriveNoteBackupKey(viewingKeyBytes: Uint8Array): Promise<Uint8Array> {
  if (viewingKeyBytes.length !== 32) {
    throw new Error('Viewing key must be 32 bytes to encrypt or decrypt backups.');
  }
  const prefix = enc('janus:v3:note-backup|');
  const material = new Uint8Array(prefix.length + viewingKeyBytes.length);
  material.set(prefix, 0);
  material.set(viewingKeyBytes, prefix.length);
  const digest = await globalThis.crypto.subtle.digest('SHA-256', toArrayBuffer(material));
  return new Uint8Array(digest);
}

/**
 * Encrypts pending Privacy Cash notes with a Viewing-Key-derived XChaCha20-Poly1305 key so backups
 * contain zero plaintext addresses, blindings, amounts, commitments, or transaction signatures.
 */
export async function encryptNotesBackup<T>(
  notes: T[],
  viewingKeyBytes: Uint8Array,
  scope: 'root' | 'shield',
): Promise<EncryptedNotesBackup> {
  const exportedAtUnix = Math.floor(Date.now() / 1000);
  const encKey = await deriveNoteBackupKey(viewingKeyBytes);
  const nonce = new Uint8Array(24);
  globalThis.crypto.getRandomValues(nonce);
  const aad = enc(`${NOTES_BACKUP_SCHEMA}|${scope}|${exportedAtUnix}`);
  const plaintext = enc(JSON.stringify(notes));
  const ciphertext = xchacha20poly1305(encKey, nonce, aad).encrypt(plaintext);
  return {
    schema: NOTES_BACKUP_SCHEMA,
    version: 3,
    scope,
    exportedAtUnix,
    nonce_b64: bytesToBase64(nonce),
    ciphertext_b64: bytesToBase64(ciphertext),
  };
}

/**
 * Decrypts a v3 XChaCha20-Poly1305 encrypted Privacy Cash notes backup using the active Shield's Viewing Key.
 */
export async function decryptNotesBackup<T = unknown>(
  envelope: unknown,
  viewingKeyBytes: Uint8Array,
): Promise<T[]> {
  if (!envelope || typeof envelope !== 'object') {
    throw new Error('Invalid backup payload.');
  }
  const env = envelope as Record<string, unknown>;
  if (env.schema !== NOTES_BACKUP_SCHEMA || env.version !== 3) {
    throw new Error('Unsupported encrypted backup schema.');
  }
  const scope = env.scope === 'root' || env.scope === 'shield' ? env.scope : null;
  const exportedAtUnix = typeof env.exportedAtUnix === 'number' ? env.exportedAtUnix : null;
  if (!scope || exportedAtUnix === null || typeof env.nonce_b64 !== 'string' || typeof env.ciphertext_b64 !== 'string') {
    throw new Error('Malformed encrypted backup header.');
  }
  const encKey = await deriveNoteBackupKey(viewingKeyBytes);
  const aad = enc(`${NOTES_BACKUP_SCHEMA}|${scope}|${exportedAtUnix}`);
  const nonce = base64ToBytes(env.nonce_b64);
  const ciphertext = base64ToBytes(env.ciphertext_b64);
  let plaintext: Uint8Array;
  try {
    plaintext = xchacha20poly1305(encKey, nonce, aad).decrypt(ciphertext);
  } catch {
    throw new Error('Could not decrypt backup. Unlock the matching Root Wallet + PIN Shield first.');
  }
  const parsed = JSON.parse(new TextDecoder().decode(plaintext));
  if (!Array.isArray(parsed)) {
    throw new Error('Decrypted backup payload is not a note list.');
  }
  return parsed as T[];
}

/**
 * Builds Tag 1 (`AnchorReceipt`) for `janus-guard` (`JANUsAZb...`) to write an immutable
 * 129-byte (`JANUSVK1`) Viewing Key commitment PDA on Solana.
 */
export function buildAnchorReceiptIx(opts: {
  sessionSigner: PublicKey;
  nonce: bigint;
  commitmentHashHex: string;
  associationSetRootHex: string;
  venueId: number;
  issuedAtUnix?: number;
}): { ix: TransactionInstruction; receiptPda: PublicKey } {
  const programId = new PublicKey(JANUS_GUARD_PROGRAM_ID);
  const commitment = hex32ToBytes(opts.commitmentHashHex, 'commitmentHashHex');
  const aspRoot = hex32ToBytes(opts.associationSetRootHex, 'associationSetRootHex');

  const nonceBytes = new Uint8Array(8);
  new DataView(nonceBytes.buffer).setBigUint64(0, opts.nonce, true);

  const [receiptPda] = PublicKey.findProgramAddressSync(
    [enc('janus_receipt'), opts.sessionSigner.toBytes(), nonceBytes],
    programId,
  );

  const issuedAt = BigInt(opts.issuedAtUnix ?? Math.floor(Date.now() / 1000));
  const data = new Uint8Array(82);
  data[0] = 1;
  data.set(nonceBytes, 1);
  data.set(commitment, 9);
  data.set(aspRoot, 41);
  data[73] = opts.venueId & 0xff;
  new DataView(data.buffer).setBigInt64(74, issuedAt, true);

  const ix = new TransactionInstruction({
    programId,
    keys: [
      { pubkey: opts.sessionSigner, isSigner: true, isWritable: true },
      { pubkey: receiptPda, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data: typeof globalThis.Buffer !== 'undefined' ? globalThis.Buffer.from(data) : (data as any),
  });

  return { ix, receiptPda };
}

function toArrayBuffer(u8: Uint8Array): ArrayBuffer {
  return u8.buffer.slice(u8.byteOffset, u8.byteOffset + u8.byteLength) as ArrayBuffer;
}

/**
 * Builds an explicit domain- and cluster-bound message for 1-click private wallet unlock (no PIN).
 */
export function buildInstantUnlockMessage(
  domain: string,
  cluster: string,
  sessionIndex: number,
): Uint8Array {
  const cleanDomain = domain.trim().toLowerCase();
  const payload = [
    'Janus Private Wallet Unlock v2',
    `Domain: ${cleanDomain}`,
    `Cluster: ${cluster.trim()}`,
    `Vault Index: ${sessionIndex}`,
    'Approve once to unlock your private trading wallet on this device.',
  ].join('\n');
  return enc(payload);
}

/**
 * Builds an explicit domain- and cluster-bound message for 2-factor Janus Shield derivation.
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
 * 1-Click instant private wallet keypair derivation (zero PIN friction, domain- and cluster-bound).
 */
export async function deriveInstantSessionKeypair(
  signatureBytes: Uint8Array,
  domain: string,
  sessionIndex: number,
): Promise<Keypair> {
  if (signatureBytes.length < 32) {
    throw new Error('Expected Ed25519 signature of at least 32 bytes');
  }
  const seed = await hkdfExpand32(
    signatureBytes,
    'janus:v2:instant-shield-salt',
    `janus:v2:instant-ed25519:${domain.trim().toLowerCase()}:${sessionIndex}`,
  );
  return Keypair.fromSeed(seed);
}

/**
 * 1-Click instant domain-separated Viewing Key derivation (mathematically separate from spend seed).
 */
export async function deriveInstantViewingKeyBytes(
  signatureBytes: Uint8Array,
  scopeId: string,
  sessionIndex = 0,
  cluster = 'mainnet-beta',
): Promise<Uint8Array> {
  if (signatureBytes.length < 32) {
    throw new Error('Expected Ed25519 signature of at least 32 bytes');
  }
  return deriveViewingKeyFromEntropy(signatureBytes, cluster, sessionIndex, scopeId);
}

/**
 * 2-Factor Janus Shield keypair derivation: combines wallet signature bytes with a user passphrase/PIN via PBKDF2-HMAC-SHA256 (210k rounds) + HKDF.
 * Use a strong passphrase (12+ chars) if you need resistance against offline brute-force in the event a signature is phished.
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
  unrealizedPnlUsdcMicro?: number;
  feesPaidUsdcMicro: number;
  feesExcluded?: boolean;
  netExitUsdcMicro: number;
  associationSetRootHex: string;
  txSignatures: string[];
  accountingNote?: string;
  scopeId?: string;
  issuedAtUnix?: number;
}) {
  const scope = {
    cluster: opts.vault.cluster,
    session_index: opts.vault.index,
    scope_id: opts.scopeId || 'audit-2026',
  };
  const issuedAt = opts.issuedAtUnix ?? Math.floor(Date.now() / 1000);
  const rootHex = opts.associationSetRootHex?.trim();
  if (!rootHex || rootHex.length < 16 || /^0+$/.test(rootHex)) {
    throw new Error('Live Privacy Cash association-set root is required to sign a Viewing Key.');
  }

  const payload = {
    root_wallet: opts.rootWallet,
    session_wallet: opts.vault.pubkey,
    exit_recipient: opts.exitRecipient,
    venue: opts.venue,
    deposited_usdc: opts.depositedUsdcMicro,
    realized_pnl_usdc: opts.realizedPnlUsdcMicro,
    ...(opts.unrealizedPnlUsdcMicro !== undefined
      ? { unrealized_pnl_usdc: opts.unrealizedPnlUsdcMicro }
      : {}),
    fees_paid_usdc: opts.feesPaidUsdcMicro,
    fees_excluded: Boolean(opts.feesExcluded),
    net_exit_usdc: opts.netExitUsdcMicro,
    association_set_root_hex: rootHex,
    tx_signatures: opts.txSignatures,
    ...(opts.accountingNote ? { accounting_note: opts.accountingNote } : {}),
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
 * Builds Tag 2 (`AssertExitUnlinkability`) for `janus-guard` (`JANUsAZb...`).
 * Computes salted SHA-256 commitments over the root wallet and its USDC ATA so no plaintext
 * root address ever appears inside the exit transaction.
 */
export async function buildAssertExitUnlinkabilityIx(opts: {
  sessionSigner: PublicKey;
  rootPubkey: PublicKey;
  usdcMint?: PublicKey;
  salt?: Uint8Array;
}): Promise<TransactionInstruction> {
  const tokenProg = new PublicKey(SPL_TOKEN_PROGRAM_ADDR);
  const ataProg = new PublicKey(ASSOCIATED_TOKEN_PROGRAM_ADDR);
  const mint = opts.usdcMint ?? new PublicKey(USDC_MINT_ADDR);

  const [rootUsdcAta] = PublicKey.findProgramAddressSync(
    [opts.rootPubkey.toBytes(), tokenProg.toBytes(), mint.toBytes()],
    ataProg,
  );

  const salt = opts.salt ?? globalThis.crypto.getRandomValues(new Uint8Array(32));
  if (salt.length !== 32) {
    throw new Error('AssertExitUnlinkability salt must be exactly 32 bytes');
  }

  const hashSalted = async (keyBytes: Uint8Array): Promise<Uint8Array> => {
    const preimage = new Uint8Array(64);
    preimage.set(salt, 0);
    preimage.set(keyBytes, 32);
    const digest = await globalThis.crypto.subtle.digest('SHA-256', toArrayBuffer(preimage));
    return new Uint8Array(digest);
  };

  const [hRoot, hRootAta] = await Promise.all([
    hashSalted(opts.rootPubkey.toBytes()),
    hashSalted(rootUsdcAta.toBytes()),
  ]);

  const data = new Uint8Array(98);
  data[0] = 2;
  data.set(salt, 1);
  data[33] = 2;
  data.set(hRoot, 34);
  data.set(hRootAta, 66);

  return new TransactionInstruction({
    programId: new PublicKey(JANUS_GUARD_PROGRAM_ID),
    keys: [
      { pubkey: opts.sessionSigner, isSigner: true, isWritable: false },
      { pubkey: new PublicKey(SYSVAR_INSTRUCTIONS_ADDR), isSigner: false, isWritable: false },
    ],
    data: typeof globalThis.Buffer !== 'undefined' ? globalThis.Buffer.from(data) : (data as any),
  });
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
    throw new Error('Use a fresh wallet. Sending back to your connected wallet links them on-chain.');
  }
  if (knownCluster.includes(parsedDest.toBase58())) {
    throw new Error('Use a fresh wallet. This address is already linked to your connected wallet.');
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


export function useSessionKey() {
  function setActiveSession(session: ActiveJanusVault | null) {
    activeSession.value = session;
    if (!session) vaultBalances.value = null;
  }


  async function deriveAndActivate(opts: {
    signMessage: (msg: Uint8Array) => Promise<Uint8Array>;
    sessionPin?: string;
    sessionIndex: number;
    domain?: string;
    cluster?: string;
  }): Promise<ActiveJanusVault> {
    const domain =
      opts.domain ||
      (typeof window !== 'undefined' ? window.location.host || 'localhost' : 'localhost');
    const cluster = opts.cluster || 'mainnet-beta';
    const trimmedPin = opts.sessionPin?.trim() || '';
    const msg = trimmedPin
      ? buildDomainDerivationMessage(domain, cluster, opts.sessionIndex)
      : buildInstantUnlockMessage(domain, cluster, opts.sessionIndex);
    const sig = await opts.signMessage(msg);
    const keypair = trimmedPin
      ? await deriveSessionKeypair(sig, trimmedPin, domain, opts.sessionIndex)
      : await deriveInstantSessionKeypair(sig, domain, opts.sessionIndex);
    const vkBytes = trimmedPin
      ? await deriveViewingKeyBytes(sig, trimmedPin, 'audit-2026', domain, opts.sessionIndex, cluster)
      : await deriveInstantViewingKeyBytes(sig, 'audit-2026', opts.sessionIndex, cluster);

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
    buildInstantUnlockMessage,
    buildDomainDerivationMessage,
    deriveInstantSessionKeypair,
    deriveInstantViewingKeyBytes,
    deriveSessionKeypair,
    deriveViewingKeyBytes,
    deriveViewingKeyFromEntropy,
    buildAndSignViewingEnvelope,
    buildAnchorReceiptIx,
    buildAssertExitUnlinkabilityIx,
    decryptNotesBackup,
    encryptNotesBackup,
    validateExitTarget,
    formatMicroUsd,
    shortAddress,
  };
}
