import { keccak_256 } from '@noble/hashes/sha3.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { ed25519 } from '@noble/curves/ed25519.js';
import {
  AddressLookupTableAccount,
  ComputeBudgetProgram,
  PublicKey,
  SystemProgram,
  TransactionInstruction,
  TransactionMessage,
  VersionedTransaction,
  type Keypair,
} from '@solana/web3.js';
import {
  BN254_FIELD_SIZE,
  PRIVACY_CASH_SIGN_MESSAGE,
  generateCsprngBlinding,
  generateMtuSafeUtxoBlinding,
  proveInWorker,
} from './usePrivacyCash';
import { decryptNotesBackup, encryptNotesBackup } from './useSessionKey';

export const PRIVACY_CASH_PROGRAM_ID = new PublicKey('9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD');
export const PRIVACY_CASH_FEE_RECIPIENT = new PublicKey('97rSMQUukMDjA7PYErccyx7ZxbHvSDaeXp2ig5BwSrTf');
export const PRIVACY_CASH_ALT_ADDRESS = new PublicKey('HEN49U2ySJ85Vc78qprSW9y6mFDhs1NczRxyppNHjofe');
export const USDC_MINT_PK = new PublicKey('EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v');

const TOKEN_PROGRAM_PK = new PublicKey('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA');
const ATA_PROGRAM_PK = new PublicKey('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL');
const ENCRYPTION_VERSION_V2 = Uint8Array.from([0, 0, 0, 0, 0, 0, 0, 2]);
const TRANSACT_SPL_DISC = Uint8Array.from([154, 66, 244, 204, 78, 225, 163, 151]);

const enc = new TextEncoder();
const dec = new TextDecoder();

export interface PrivacyCashKeys {
  encryptionKeyV2: Uint8Array;
  utxoPrivKeyV2: bigint;
  utxoPubkey: string;
}

export interface PendingPrivacyNote {
  ownerPubkey: string;
  amountMicro: string;
  blinding: string;
  index: number;
  mintAddress: string;
  commitment: string;
  encryptedHex: string;
  depositSignature: string;
  createdAtUnix: number;
  unconfirmed?: boolean;
}

export interface SerializedExtData {
  recipient: PublicKey;
  extAmount: bigint;
  encryptedOutput1: Uint8Array;
  encryptedOutput2: Uint8Array;
  fee: bigint;
  feeRecipient: PublicKey;
  mintAddress: PublicKey;
}

export function bytesToBigIntBE(bytes: Uint8Array): bigint {
  let n = 0n;
  for (const b of bytes) n = (n << 8n) | BigInt(b);
  return n;
}

export function bytesToBigIntLE(bytes: Uint8Array): bigint {
  let n = 0n;
  for (let i = bytes.length - 1; i >= 0; i--) n = (n << 8n) | BigInt(bytes[i]!);
  return n;
}

export function bigIntToBytesBE(value: bigint, length = 32): Uint8Array {
  const out = new Uint8Array(length);
  let v = value;
  for (let i = length - 1; i >= 0; i--) {
    out[i] = Number(v & 0xffn);
    v >>= 8n;
  }
  return out;
}

export function bytesToHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export function hexToBytes(hex: string): Uint8Array {
  const clean = hex.trim().toLowerCase();
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = Number.parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function concatBytes(...parts: Uint8Array[]): Uint8Array {
  const total = parts.reduce((acc, p) => acc + p.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const p of parts) {
    out.set(p, off);
    off += p.length;
  }
  return out;
}

function b64ToBytes(b64: string): Uint8Array {
  if (typeof Buffer !== 'undefined') return Uint8Array.from(Buffer.from(b64, 'base64'));
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function bytesToB64(bytes: Uint8Array): string {
  if (typeof Buffer !== 'undefined') return Buffer.from(bytes).toString('base64');
  let bin = '';
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin);
}

function u32le(n: number): Uint8Array {
  const buf = new Uint8Array(4);
  new DataView(buf.buffer).setUint32(0, n, true);
  return buf;
}

function i64le(n: bigint): Uint8Array {
  const buf = new Uint8Array(8);
  new DataView(buf.buffer).setBigInt64(0, n, true);
  return buf;
}

function u64le(n: bigint): Uint8Array {
  const buf = new Uint8Array(8);
  new DataView(buf.buffer).setBigUint64(0, n, true);
  return buf;
}

export function deriveAtaAddress(owner: PublicKey, mint: PublicKey = USDC_MINT_PK): PublicKey {
  const [ata] = PublicKey.findProgramAddressSync(
    [owner.toBytes(), TOKEN_PROGRAM_PK.toBytes(), mint.toBytes()],
    ATA_PROGRAM_PK,
  );
  return ata;
}

export function getMintAddressField(mint: PublicKey): string {
  if (mint.toBase58() === '11111111111111111111111111111112') return mint.toBase58();
  return bytesToBigIntBE(mint.toBytes().slice(0, 31)).toString();
}

export function derivePrivacyCashKeysFromSignature(
  signature: Uint8Array,
  poseidonHash: (inputs: string[]) => string,
): PrivacyCashKeys {
  const encryptionKeyV2 = keccak_256(signature);
  const hashedSeedV2 = keccak_256(encryptionKeyV2);
  const utxoPrivKeyV2 = bytesToBigIntBE(hashedSeedV2) % BN254_FIELD_SIZE;
  const utxoPubkey = poseidonHash([utxoPrivKeyV2.toString()]);
  return { encryptionKeyV2, utxoPrivKeyV2, utxoPubkey };
}

export async function encryptUtxoV2(
  encryptionKeyV2: Uint8Array,
  utxo: { amountMicro: string; blinding: string; index: number; mintAddress: string },
): Promise<Uint8Array> {
  const payload = enc.encode(`${utxo.amountMicro}|${utxo.blinding}|${utxo.index}|${utxo.mintAddress}`);
  const iv = new Uint8Array(12);
  globalThis.crypto.getRandomValues(iv);
  const key = await globalThis.crypto.subtle.importKey(
    'raw',
    Uint8Array.from(encryptionKeyV2).buffer,
    { name: 'AES-GCM' },
    false,
    ['encrypt'],
  );
  const sealed = new Uint8Array(
    await globalThis.crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, payload),
  );
  // WebCrypto appends 16-byte tag at end; Privacy Cash V2 puts [version(8)][iv(12)][tag(16)][cipher].
  const cipher = sealed.subarray(0, sealed.length - 16);
  const authTag = sealed.subarray(sealed.length - 16);
  return concatBytes(ENCRYPTION_VERSION_V2, iv, authTag, cipher);
}

export async function decryptUtxoV2(
  encryptionKeyV2: Uint8Array,
  encrypted: Uint8Array,
): Promise<{ amountMicro: string; blinding: string; index: number; mintAddress: string }> {
  if (encrypted.length < 36) throw new Error('Invalid V2 UTXO ciphertext length');
  const iv = encrypted.subarray(8, 20);
  const authTag = encrypted.subarray(20, 36);
  const cipher = encrypted.subarray(36);
  const combined = concatBytes(cipher, authTag);
  const key = await globalThis.crypto.subtle.importKey(
    'raw',
    Uint8Array.from(encryptionKeyV2).buffer,
    { name: 'AES-GCM' },
    false,
    ['decrypt'],
  );
  const plain = new Uint8Array(
    await globalThis.crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: Uint8Array.from(iv) },
      key,
      Uint8Array.from(combined),
    ),
  );
  const [amountMicro, blinding, indexStr, mintAddress] = dec.decode(plain).split('|');
  if (!amountMicro || !blinding || indexStr === undefined || !mintAddress) {
    throw new Error('Malformed V2 UTXO plaintext');
  }
  return { amountMicro, blinding, index: Number(indexStr), mintAddress };
}

export function computeExtDataHash(extData: SerializedExtData): Uint8Array {
  const borshBytes = concatBytes(
    extData.recipient.toBytes(),
    i64le(extData.extAmount),
    u32le(extData.encryptedOutput1.length),
    extData.encryptedOutput1,
    u32le(extData.encryptedOutput2.length),
    extData.encryptedOutput2,
    u64le(extData.fee),
    extData.feeRecipient.toBytes(),
    extData.mintAddress.toBytes(),
  );
  return sha256(borshBytes);
}

export function parseGroth16ProofToBytes(proof: {
  pi_a: string[];
  pi_b: string[][];
  pi_c: string[];
}): { proofA: Uint8Array; proofB: Uint8Array; proofC: Uint8Array } {
  // Matches privacycash@1.3.3/dist/utils/prover.js (compressed=false): raw (pi_a[0], pi_a[1]) BE;
  // Privacy Cash's Solana program handles BN254 G1 negation on-chain.
  const proofA = concatBytes(
    bigIntToBytesBE(BigInt(proof.pi_a[0]!), 32),
    bigIntToBytesBE(BigInt(proof.pi_a[1]!), 32),
  );
  // Reverse concatenated LE([c0, c1]) => BE([c1, c0]) for Solana alt_bn128 pairing layout.
  const proofB = concatBytes(
    bigIntToBytesBE(BigInt(proof.pi_b[0]![1]!), 32),
    bigIntToBytesBE(BigInt(proof.pi_b[0]![0]!), 32),
    bigIntToBytesBE(BigInt(proof.pi_b[1]![1]!), 32),
    bigIntToBytesBE(BigInt(proof.pi_b[1]![0]!), 32),
  );
  const proofC = concatBytes(
    bigIntToBytesBE(BigInt(proof.pi_c[0]!), 32),
    bigIntToBytesBE(BigInt(proof.pi_c[1]!), 32),
  );
  return { proofA, proofB, proofC };
}

export function parsePublicSignalsToBytes(publicSignals: string[]): Uint8Array[] {
  return publicSignals.map((sig) => bigIntToBytesBE(BigInt(sig), 32));
}

export function serializeProofAndExtData(
  proofBytes: { proofA: Uint8Array; proofB: Uint8Array; proofC: Uint8Array },
  signalBytes: Uint8Array[],
  extData: Pick<SerializedExtData, 'extAmount' | 'fee' | 'encryptedOutput1' | 'encryptedOutput2'>,
): Uint8Array {
  return concatBytes(
    TRANSACT_SPL_DISC,
    proofBytes.proofA,
    proofBytes.proofB,
    proofBytes.proofC,
    signalBytes[0]!, // root
    signalBytes[1]!, // publicAmount
    signalBytes[2]!, // extDataHash
    signalBytes[3]!, // nullifier0
    signalBytes[4]!, // nullifier1
    signalBytes[5]!, // commitment0
    signalBytes[6]!, // commitment1
    i64le(extData.extAmount),
    u64le(extData.fee),
    u32le(extData.encryptedOutput1.length),
    extData.encryptedOutput1,
    u32le(extData.encryptedOutput2.length),
    extData.encryptedOutput2,
  );
}

export function findNullifierPdas(n0: Uint8Array, n1: Uint8Array) {
  const [nullifier0] = PublicKey.findProgramAddressSync([enc.encode('nullifier0'), n0], PRIVACY_CASH_PROGRAM_ID);
  const [nullifier1] = PublicKey.findProgramAddressSync([enc.encode('nullifier1'), n1], PRIVACY_CASH_PROGRAM_ID);
  const [nullifier2] = PublicKey.findProgramAddressSync([enc.encode('nullifier0'), n1], PRIVACY_CASH_PROGRAM_ID);
  const [nullifier3] = PublicKey.findProgramAddressSync([enc.encode('nullifier1'), n0], PRIVACY_CASH_PROGRAM_ID);
  return { nullifier0, nullifier1, nullifier2, nullifier3 };
}

export function computeUtxoNullifierPdas(
  poseidonHash: (arr: string[]) => string,
  amountMicro: string,
  utxoPubkey: string,
  blinding: string,
  index: number,
  utxoPrivKeyV2: bigint,
  mint: PublicKey = USDC_MINT_PK,
): { commitment: string; nullifier0Pda: PublicKey; nullifier1Pda: PublicKey } {
  const mintField = getMintAddressField(mint);
  const commitment = utxoCommitment(poseidonHash, amountMicro, utxoPubkey, blinding, mintField);
  const nStr = utxoNullifier(poseidonHash, commitment, index, utxoPrivKeyV2);
  const nBytes = bigIntToBytesBE(BigInt(nStr), 32);
  const [nullifier0Pda] = PublicKey.findProgramAddressSync([enc.encode('nullifier0'), nBytes], PRIVACY_CASH_PROGRAM_ID);
  const [nullifier1Pda] = PublicKey.findProgramAddressSync([enc.encode('nullifier1'), nBytes], PRIVACY_CASH_PROGRAM_ID);
  return { commitment, nullifier0Pda, nullifier1Pda };
}

function utxoCommitment(
  hash: (arr: string[]) => string,
  amountMicro: string,
  pubkey: string,
  blinding: string,
  mintField: string,
): string {
  return hash([amountMicro, pubkey, blinding, mintField]);
}

function utxoNullifier(
  hash: (arr: string[]) => string,
  commitment: string,
  index: number,
  privKey: bigint,
): string {
  const sig = hash([privKey.toString(), commitment, String(index)]);
  return hash([commitment, String(index), sig]);
}

export function pendingNoteStorageKey(ownerPubkey: string): string {
  return `janus:pc_pending_note:v2:${ownerPubkey}`;
}

export function readPendingPrivacyNotes(ownerPubkey: string): PendingPrivacyNote[] {
  if (typeof window === 'undefined' || !window.localStorage || !ownerPubkey) return [];
  try {
    const raw = window.localStorage.getItem(pendingNoteStorageKey(ownerPubkey));
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    const arr = Array.isArray(parsed) ? parsed : [parsed];
    return arr.filter((n): n is PendingPrivacyNote => Boolean(n?.commitment && n?.encryptedHex));
  } catch {
    return [];
  }
}

export function encryptedNoteStorageKey(ownerPubkey: string): string {
  return `janus:pc_pending_note:v3:${ownerPubkey}`;
}

async function writePendingPrivacyNotesEncrypted(
  ownerPubkey: string,
  notes: PendingPrivacyNote[],
  viewingKeyBytes: Uint8Array,
  scope: 'root' | 'shield',
): Promise<void> {
  if (typeof window === 'undefined' || !window.localStorage || !ownerPubkey) return;
  try {
    if (!notes.length) {
      window.localStorage.removeItem(encryptedNoteStorageKey(ownerPubkey));
    } else {
      const env = await encryptNotesBackup(notes, viewingKeyBytes, scope);
      window.localStorage.setItem(encryptedNoteStorageKey(ownerPubkey), JSON.stringify(env));
    }
    window.localStorage.removeItem(pendingNoteStorageKey(ownerPubkey));
  } catch {
    // Ignore storage quota issues.
  }
}

export async function readPendingPrivacyNotesEncrypted(
  ownerPubkey: string,
  viewingKeyBytes: Uint8Array,
  scope: 'root' | 'shield',
): Promise<PendingPrivacyNote[]> {
  if (typeof window === 'undefined' || !window.localStorage || !ownerPubkey) return [];
  let notes: PendingPrivacyNote[] = [];
  try {
    const raw = window.localStorage.getItem(encryptedNoteStorageKey(ownerPubkey));
    if (raw) {
      const parsed = JSON.parse(raw);
      const dec = await decryptNotesBackup<PendingPrivacyNote>(parsed, viewingKeyBytes);
      notes = dec.filter((n): n is PendingPrivacyNote => Boolean(n?.commitment && n?.encryptedHex));
    }
  } catch {
    notes = [];
  }
  const legacy = readPendingPrivacyNotes(ownerPubkey);
  if (legacy.length) {
    const seen = new Set(notes.map((n) => n.commitment));
    for (const n of legacy) {
      if (!seen.has(n.commitment)) {
        notes.push(n);
        seen.add(n.commitment);
      }
    }
    await writePendingPrivacyNotesEncrypted(ownerPubkey, notes, viewingKeyBytes, scope);
  }
  return notes;
}

export async function addPendingPrivacyNoteEncrypted(
  note: PendingPrivacyNote,
  viewingKeyBytes: Uint8Array,
  scope: 'root' | 'shield',
): Promise<void> {
  const existing = (await readPendingPrivacyNotesEncrypted(note.ownerPubkey, viewingKeyBytes, scope)).filter(
    (n) => n.commitment !== note.commitment,
  );
  await writePendingPrivacyNotesEncrypted(note.ownerPubkey, [note, ...existing], viewingKeyBytes, scope);
}

export async function removePendingPrivacyNoteEncrypted(
  ownerPubkey: string,
  commitment: string,
  viewingKeyBytes: Uint8Array,
  scope: 'root' | 'shield',
): Promise<void> {
  const remaining = (await readPendingPrivacyNotesEncrypted(ownerPubkey, viewingKeyBytes, scope)).filter(
    (n) => n.commitment !== commitment,
  );
  await writePendingPrivacyNotesEncrypted(ownerPubkey, remaining, viewingKeyBytes, scope);
}

export interface PrivacyCashApiClient {
  getPrivacyTelemetry: () => Promise<any>;
  getPrivacyAlt: () => Promise<{ address: string; data_base64: string }>;
  getExecContext: () => Promise<{ blockhash: string; last_valid_block_height: number; cu_price_micro_lamports: number }>;
  getPrivacyMerkleProof: (commitments: string, token?: 'sol' | 'usdc') => Promise<any>;
  checkPrivacyUtxoIndexed: (encryptedHex: string, token?: string) => Promise<{ exists?: boolean }>;
  checkPrivacyNullifiers?: (pdas: string[]) => Promise<{ spent?: boolean[] }>;
  postPrivacyUtxosIndices?: (encryptedOutputs: string[], token?: 'sol' | 'usdc') => Promise<{ indices?: number[] }>;
  relayPrivacyDeposit: (isSpl: boolean, payload: Record<string, any>) => Promise<any>;
  relayPrivacyWithdraw: (isSpl: boolean, payload: Record<string, any>) => Promise<any>;
}

export const BLOCKHASH_EXPIRY_WINDOW_SEC = 120;

export type ReconcileNoteResult =
  | { status: 'confirmed' }
  | { status: 'too_recent'; waitSeconds: number }
  | { status: 'expired_not_indexed' }
  | { status: 'dismissed' };

/**
 * Checks whether an `unconfirmed` deposit actually landed in the Privacy Cash pool before
 * allowing removal. If indexed, clears `unconfirmed`; if absent inside Solana's ~2 min
 * blockhash window, refuses deletion; once expired and `deleteIfExpired` is true, deletes it.
 */
export async function reconcileUnconfirmedNote(opts: {
  note: PendingPrivacyNote;
  api: Pick<PrivacyCashApiClient, 'checkPrivacyUtxoIndexed'>;
  viewingKeyBytes: Uint8Array;
  noteScope: 'root' | 'shield';
  deleteIfExpired?: boolean;
  nowUnix?: number;
  blockhashWindowSec?: number;
}): Promise<ReconcileNoteResult> {
  const res = await opts.api.checkPrivacyUtxoIndexed(opts.note.encryptedHex, 'usdc');
  if (res?.exists) {
    const confirmed: PendingPrivacyNote = { ...opts.note };
    delete confirmed.unconfirmed;
    await addPendingPrivacyNoteEncrypted(confirmed, opts.viewingKeyBytes, opts.noteScope);
    return { status: 'confirmed' };
  }
  const now = opts.nowUnix ?? Math.floor(Date.now() / 1000);
  const windowSec = opts.blockhashWindowSec ?? BLOCKHASH_EXPIRY_WINDOW_SEC;
  const age = Math.max(0, now - (opts.note.createdAtUnix || 0));
  if (age < windowSec) {
    return { status: 'too_recent', waitSeconds: Math.max(1, windowSec - age) };
  }
  if (opts.deleteIfExpired) {
    await removePendingPrivacyNoteEncrypted(
      opts.note.ownerPubkey,
      opts.note.commitment,
      opts.viewingKeyBytes,
      opts.noteScope,
    );
    return { status: 'dismissed' };
  }
  return { status: 'expired_not_indexed' };
}

/**
 * Checks on-chain nullifier PDAs via `/api/privacy/nullifiers/check`. If the note is
 * already spent on-chain, removes the stale local note and returns true.
 */
export async function checkNoteAlreadySpent(opts: {
  note: PendingPrivacyNote;
  leafIndex: number;
  keys: PrivacyCashKeys;
  poseidonHash: (arr: string[]) => string;
  api: Pick<PrivacyCashApiClient, 'checkPrivacyNullifiers'>;
  viewingKeyBytes: Uint8Array;
  noteScope: 'root' | 'shield';
}): Promise<boolean> {
  if (!opts.api.checkPrivacyNullifiers) return false;
  const { nullifier0Pda, nullifier1Pda } = computeUtxoNullifierPdas(
    opts.poseidonHash,
    opts.note.amountMicro,
    opts.keys.utxoPubkey,
    opts.note.blinding,
    opts.leafIndex,
    opts.keys.utxoPrivKeyV2,
    USDC_MINT_PK,
  );
  const res = await opts.api.checkPrivacyNullifiers([
    nullifier0Pda.toBase58(),
    nullifier1Pda.toBase58(),
  ]);
  if (res?.spent?.some(Boolean)) {
    await removePendingPrivacyNoteEncrypted(
      opts.note.ownerPubkey,
      opts.note.commitment,
      opts.viewingKeyBytes,
      opts.noteScope,
    );
    if (typeof window !== 'undefined' && window.localStorage) {
      window.localStorage.removeItem(pendingNoteStorageKey(opts.note.ownerPubkey));
    }
    return true;
  }
  return false;
}

const cachedSignatures = new Map<string, Uint8Array>();

export function clearPrivacyCashCache(): void {
  for (const sig of cachedSignatures.values()) {
    sig.fill(0);
  }
  cachedSignatures.clear();
}

export async function getPrivacyCashKeys(
  ownerPubkey: string,
  signMessage: (msg: Uint8Array) => Promise<Uint8Array>,
): Promise<PrivacyCashKeys> {
  const { WasmFactory } = await import('@lightprotocol/hasher.rs');
  const lightWasm = await WasmFactory.getInstance();
  let sig = cachedSignatures.get(ownerPubkey);
  if (!sig) {
    sig = await signMessage(enc.encode(PRIVACY_CASH_SIGN_MESSAGE));
    cachedSignatures.set(ownerPubkey, sig);
  }
  return derivePrivacyCashKeysFromSignature(sig, (arr) => lightWasm.poseidonHashString(arr));
}

async function waitForIndexed(
  api: PrivacyCashApiClient,
  encryptedHex: string,
  onStage?: (msg: string) => void,
): Promise<boolean> {
  onStage?.('Waiting for Privacy Cash pool indexer...');
  for (let i = 0; i < 15; i++) {
    await new Promise((r) => setTimeout(r, 2000));
    try {
      const res = await api.checkPrivacyUtxoIndexed(encryptedHex, 'usdc');
      if (res?.exists) return true;
    } catch {
      // Indexer polling retries cleanly.
    }
  }
  return false;
}

/**
 * Saves an encrypted `unconfirmed` note before calling the relayer so a relay timeout
 * or ambiguous failure never loses a deposit that landed on-chain. Definitive pre-broadcast
 * rejections (400 / 403) remove the draft note.
 */
export async function submitDepositWithPrePersist(opts: {
  note: PendingPrivacyNote;
  signedTransaction: string;
  api: Pick<PrivacyCashApiClient, 'relayPrivacyDeposit'>;
  viewingKeyBytes: Uint8Array;
  noteScope: 'root' | 'shield';
}): Promise<{ note: PendingPrivacyNote; signature: string }> {
  const draft: PendingPrivacyNote = { ...opts.note, unconfirmed: true };
  await addPendingPrivacyNoteEncrypted(draft, opts.viewingKeyBytes, opts.noteScope);
  try {
    const relayRes = await opts.api.relayPrivacyDeposit(true, {
      signedTransaction: opts.signedTransaction,
      senderAddress: opts.note.ownerPubkey,
      mintAddress: opts.note.mintAddress,
    });
    const sig = String(relayRes?.signature || '');
    const confirmed: PendingPrivacyNote = { ...draft, depositSignature: sig };
    delete confirmed.unconfirmed;
    await addPendingPrivacyNoteEncrypted(confirmed, opts.viewingKeyBytes, opts.noteScope);
    return { note: confirmed, signature: sig };
  } catch (err: any) {
    if (err?.status === 400 || err?.status === 403) {
      await removePendingPrivacyNoteEncrypted(
        opts.note.ownerPubkey,
        opts.note.commitment,
        opts.viewingKeyBytes,
        opts.noteScope,
      );
    }
    throw err;
  }
}

/** Deposits USDC from `signerPubkey` into the Privacy Cash pool and persists the UTXO note. */
export async function depositUsdcToPrivacyCash(opts: {
  amountUsdc: number;
  signerPubkey: string;
  signMessage: (msg: Uint8Array) => Promise<Uint8Array>;
  signTransaction: (txBase64: string) => Promise<string>;
  api: PrivacyCashApiClient;
  viewingKeyBytes: Uint8Array;
  noteScope?: 'root' | 'shield';
  onStage?: (stage: string) => void;
}): Promise<{ note: PendingPrivacyNote; keys: PrivacyCashKeys; signature: string; indexingPending: boolean }> {
  const amountMicro = BigInt(Math.round(opts.amountUsdc * 1_000_000));
  if (amountMicro < 2_000_000n) {
    throw new Error('Minimum in-app Privacy Cash USDC deposit is $2.00.');
  }

  opts.onStage?.('Deriving Privacy Cash UTXO key...');
  const { WasmFactory } = await import('@lightprotocol/hasher.rs');
  const lightWasm = await WasmFactory.getInstance();
  const hash = (arr: string[]) => lightWasm.poseidonHashString(arr);
  const keys = await getPrivacyCashKeys(opts.signerPubkey, opts.signMessage);

  opts.onStage?.('Fetching live Privacy Cash Merkle root...');
  const [tel, altRes] = await Promise.all([
    opts.api.getPrivacyTelemetry(),
    opts.api.getPrivacyAlt(),
  ]);
  const root = String(tel?.trees?.usdc?.root || '');
  const nextIndex = Number(tel?.trees?.usdc?.next_index ?? 0);
  if (!root || !Number.isFinite(nextIndex)) {
    throw new Error('Privacy Cash USDC pool state unavailable.');
  }

  const mintField = getMintAddressField(USDC_MINT_PK);
  const inBlinding = [generateCsprngBlinding().toString(), generateCsprngBlinding().toString()];
  const inCommitments = inBlinding.map((b) => utxoCommitment(hash, '0', keys.utxoPubkey, b, mintField));
  const inNullifiers = inCommitments.map((c) => utxoNullifier(hash, c, 0, keys.utxoPrivKeyV2));

  const outBlinding = [generateMtuSafeUtxoBlinding().toString(), generateMtuSafeUtxoBlinding().toString()];
  const outAmount = [amountMicro.toString(), '0'];
  const outCommitments = outAmount.map((amt, i) =>
    utxoCommitment(hash, amt, keys.utxoPubkey, outBlinding[i]!, mintField),
  );

  const encryptedOutput1 = await encryptUtxoV2(keys.encryptionKeyV2, {
    amountMicro: outAmount[0]!,
    blinding: outBlinding[0]!,
    index: nextIndex,
    mintAddress: USDC_MINT_PK.toBase58(),
  });
  const encryptedOutput2 = await encryptUtxoV2(keys.encryptionKeyV2, {
    amountMicro: '0',
    blinding: outBlinding[1]!,
    index: nextIndex + 1,
    mintAddress: USDC_MINT_PK.toBase58(),
  });

  const signerPk = new PublicKey(opts.signerPubkey);
  const feeRecipientAta = deriveAtaAddress(PRIVACY_CASH_FEE_RECIPIENT);
  const extData: SerializedExtData = {
    recipient: feeRecipientAta,
    extAmount: amountMicro,
    encryptedOutput1,
    encryptedOutput2,
    fee: 0n,
    feeRecipient: feeRecipientAta,
    mintAddress: USDC_MINT_PK,
  };
  const extDataHashBytes = computeExtDataHash(extData);
  const extDataHashField = bytesToBigIntLE(extDataHashBytes).toString();

  opts.onStage?.('Generating Groth16 zero-knowledge proof (~2.5s)...');
  const proved = await proveInWorker(
    {
      root,
      mintAddress: mintField,
      publicAmount: amountMicro.toString(),
      extDataHash: extDataHashField,
      inAmount: ['0', '0'],
      inPrivateKey: [keys.utxoPrivKeyV2.toString(), keys.utxoPrivKeyV2.toString()],
      inBlinding,
      inPathIndices: ['0', '0'],
      inPathElements: [Array(26).fill('0'), Array(26).fill('0')],
      inputNullifier: inNullifiers,
      outAmount,
      outBlinding,
      outPubkey: [keys.utxoPubkey, keys.utxoPubkey],
      outputCommitment: outCommitments,
    },
    45_000,
  );

  const proofBytes = parseGroth16ProofToBytes(proved.proof as any);
  const signalBytes = parsePublicSignalsToBytes(proved.publicSignals!);
  const serializedIxData = serializeProofAndExtData(proofBytes, signalBytes, extData);

  const { nullifier0, nullifier1, nullifier2, nullifier3 } = findNullifierPdas(
    signalBytes[3]!,
    signalBytes[4]!,
  );
  const [treeAccount] = PublicKey.findProgramAddressSync(
    [enc.encode('merkle_tree'), USDC_MINT_PK.toBytes()],
    PRIVACY_CASH_PROGRAM_ID,
  );
  const [globalConfig] = PublicKey.findProgramAddressSync(
    [enc.encode('global_config')],
    PRIVACY_CASH_PROGRAM_ID,
  );
  const signerAta = deriveAtaAddress(signerPk);
  const treeAta = deriveAtaAddress(globalConfig);

  const depositIx = new TransactionInstruction({
    programId: PRIVACY_CASH_PROGRAM_ID,
    keys: [
      { pubkey: treeAccount, isSigner: false, isWritable: true },
      { pubkey: nullifier0, isSigner: false, isWritable: true },
      { pubkey: nullifier1, isSigner: false, isWritable: true },
      { pubkey: nullifier2, isSigner: false, isWritable: false },
      { pubkey: nullifier3, isSigner: false, isWritable: false },
      { pubkey: globalConfig, isSigner: false, isWritable: false },
      { pubkey: signerPk, isSigner: true, isWritable: true },
      { pubkey: USDC_MINT_PK, isSigner: false, isWritable: false },
      { pubkey: signerAta, isSigner: false, isWritable: true },
      { pubkey: PRIVACY_CASH_FEE_RECIPIENT, isSigner: false, isWritable: true },
      { pubkey: feeRecipientAta, isSigner: false, isWritable: true },
      { pubkey: treeAta, isSigner: false, isWritable: true },
      { pubkey: feeRecipientAta, isSigner: false, isWritable: true },
      { pubkey: TOKEN_PROGRAM_PK, isSigner: false, isWritable: false },
      { pubkey: ATA_PROGRAM_PK, isSigner: false, isWritable: false },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data: serializedIxData as any,
  });

  const execCtx = await opts.api.getExecContext();
  const altState = AddressLookupTableAccount.deserialize(b64ToBytes(altRes.data_base64));
  const alt = new AddressLookupTableAccount({ key: PRIVACY_CASH_ALT_ADDRESS, state: altState });

  const buildMsg = (withPriority: boolean) =>
    new TransactionMessage({
      payerKey: signerPk,
      recentBlockhash: execCtx.blockhash,
      instructions: [
        ComputeBudgetProgram.setComputeUnitLimit({ units: 400_000 }),
        ...(withPriority
          ? [ComputeBudgetProgram.setComputeUnitPrice({ microLamports: Math.max(250_000, Math.min(400_000, execCtx.cu_price_micro_lamports || 250_000)) })]
          : []),
        depositIx,
      ],
    }).compileToV0Message([alt]);

  let vtx = new VersionedTransaction(buildMsg(true));
  if (vtx.serialize().length > 1232) {
    vtx = new VersionedTransaction(buildMsg(false));
  }
  if (vtx.serialize().length > 1232) {
    throw new Error(`Privacy Cash deposit transaction exceeded Solana 1,232-byte MTU (${vtx.serialize().length} B).`);
  }

  opts.onStage?.('Approve Privacy Cash USDC deposit in your wallet...');
  const signedTxB64 = await opts.signTransaction(bytesToB64(vtx.serialize()));

  opts.onStage?.('Submitting deposit via Privacy Cash relayer...');
  const encryptedHex = bytesToHex(encryptedOutput1);
  const scope = opts.noteScope ?? 'root';
  const { note, signature: sig } = await submitDepositWithPrePersist({
    note: {
      ownerPubkey: opts.signerPubkey,
      amountMicro: outAmount[0]!,
      blinding: outBlinding[0]!,
      index: nextIndex,
      mintAddress: USDC_MINT_PK.toBase58(),
      commitment: outCommitments[0]!,
      encryptedHex,
      depositSignature: '',
      createdAtUnix: Math.floor(Date.now() / 1000),
    },
    signedTransaction: signedTxB64,
    api: opts.api,
    viewingKeyBytes: opts.viewingKeyBytes,
    noteScope: scope,
  });

  const indexed = await waitForIndexed(opts.api, encryptedHex, opts.onStage);
  if (indexed && opts.api.postPrivacyUtxosIndices) {
    try {
      const idxRes = await opts.api.postPrivacyUtxosIndices([encryptedHex], 'usdc');
      const liveIdx = idxRes?.indices?.[0];
      if (typeof liveIdx === 'number' && Number.isFinite(liveIdx) && liveIdx >= 0) {
        note.index = liveIdx;
        await addPendingPrivacyNoteEncrypted(note, opts.viewingKeyBytes, scope);
      }
    } catch {
      // Index will still be re-resolved before withdrawal.
    }
  }
  return { note, keys, signature: sig, indexingPending: !indexed };
}

async function resolveLeafIndex(
  api: PrivacyCashApiClient,
  note: PendingPrivacyNote,
  proofRes: any,
): Promise<number> {
  if (api.postPrivacyUtxosIndices) {
    try {
      const idxRes = await api.postPrivacyUtxosIndices([note.encryptedHex], 'usdc');
      const liveIdx = idxRes?.indices?.[0];
      if (typeof liveIdx === 'number' && Number.isFinite(liveIdx) && liveIdx >= 0) {
        return liveIdx;
      }
    } catch {
      // Fall back to merkle proof payload if /utxos/indices is unavailable.
    }
  }
  const fromProof = proofRes?.proofs?.[0]?.leafIndex ?? proofRes?.proofs?.[0]?.index;
  return typeof fromProof === 'number' && Number.isFinite(fromProof) && fromProof >= 0 ? fromProof : note.index;
}

/** Relays a private UTXO withdrawal from the Privacy Cash pool to `recipientPubkey` (0 relayer fee surprises). */
export async function withdrawNoteFromPrivacyCash(opts: {
  note: PendingPrivacyNote;
  keys: PrivacyCashKeys;
  recipientPubkey: string;
  api: PrivacyCashApiClient;
  viewingKeyBytes: Uint8Array;
  noteScope?: 'root' | 'shield';
  onStage?: (stage: string) => void;
}): Promise<{ signature: string; netUsdc: number; feeUsdc: number; alreadySpent?: boolean }> {
  const { WasmFactory } = await import('@lightprotocol/hasher.rs');
  const lightWasm = await WasmFactory.getInstance();
  const hash = (arr: string[]) => lightWasm.poseidonHashString(arr);

  opts.onStage?.('Fetching live Privacy Cash Merkle proof...');
  const [tel, proofRes] = await Promise.all([
    opts.api.getPrivacyTelemetry(),
    opts.api.getPrivacyMerkleProof(opts.note.commitment, 'usdc'),
  ]);

  const grossMicro = Number(opts.note.amountMicro);
  const feeRate = Number(tel?.relayer_config?.withdraw_fee_rate ?? 0.0035);
  const rentUsd = Number(tel?.relayer_config?.rent_fees?.usdc ?? 0.376);
  const feeMicro = Math.floor(grossMicro * feeRate + 1_000_000 * rentUsd);
  const netMicro = Math.floor(grossMicro - feeMicro);
  if (netMicro <= 0) {
    throw new Error('Shielded note amount is too small after Privacy Cash relayer rent.');
  }

  const root = String(proofRes?.root || '');
  const nextIndex = Number(proofRes?.nextIndex ?? 0);
  const inPathElements = proofRes?.proofs?.[0]?.pathElements;
  if (!root || !Array.isArray(inPathElements)) {
    throw new Error('Note is still indexing in Privacy Cash pool. Wait a few seconds and click Deliver to Shield.');
  }

  const leafIndex = await resolveLeafIndex(opts.api, opts.note, proofRes);
  if (opts.api.checkPrivacyNullifiers) {
    try {
      const alreadySpent = await checkNoteAlreadySpent({
        note: opts.note,
        leafIndex,
        keys: opts.keys,
        poseidonHash: hash,
        api: opts.api,
        viewingKeyBytes: opts.viewingKeyBytes,
        noteScope: opts.noteScope ?? 'root',
      });
      if (alreadySpent) {
        return { signature: '', netUsdc: 0, feeUsdc: 0, alreadySpent: true };
      }
    } catch {
      // Fall through cleanly if nullifier RPC check transiently fails.
    }
  }
  const mintField = getMintAddressField(USDC_MINT_PK);
  const dummyBlinding = generateCsprngBlinding().toString();
  const dummyCommitment = utxoCommitment(hash, '0', opts.keys.utxoPubkey, dummyBlinding, mintField);
  const inNullifier0 = utxoNullifier(hash, opts.note.commitment, leafIndex, opts.keys.utxoPrivKeyV2);
  const inNullifier1 = utxoNullifier(hash, dummyCommitment, 0, opts.keys.utxoPrivKeyV2);

  const outBlinding = [generateMtuSafeUtxoBlinding().toString(), generateMtuSafeUtxoBlinding().toString()];
  const outCommitments = [
    utxoCommitment(hash, '0', opts.keys.utxoPubkey, outBlinding[0]!, mintField),
    utxoCommitment(hash, '0', opts.keys.utxoPubkey, outBlinding[1]!, mintField),
  ];

  const encryptedOutput1 = await encryptUtxoV2(opts.keys.encryptionKeyV2, {
    amountMicro: '0',
    blinding: outBlinding[0]!,
    index: nextIndex,
    mintAddress: USDC_MINT_PK.toBase58(),
  });
  const encryptedOutput2 = await encryptUtxoV2(opts.keys.encryptionKeyV2, {
    amountMicro: '0',
    blinding: outBlinding[1]!,
    index: nextIndex + 1,
    mintAddress: USDC_MINT_PK.toBase58(),
  });

  const extAmountNeg = -BigInt(netMicro);
  const feeBig = BigInt(feeMicro);
  const publicAmountField = ((extAmountNeg - feeBig + BN254_FIELD_SIZE * 4n) % BN254_FIELD_SIZE).toString();

  const recipientPk = new PublicKey(opts.recipientPubkey);
  const recipientAta = deriveAtaAddress(recipientPk);
  const feeRecipientAta = deriveAtaAddress(PRIVACY_CASH_FEE_RECIPIENT);
  const extData: SerializedExtData = {
    recipient: recipientAta,
    extAmount: extAmountNeg,
    encryptedOutput1,
    encryptedOutput2,
    fee: feeBig,
    feeRecipient: feeRecipientAta,
    mintAddress: USDC_MINT_PK,
  };
  const extDataHashField = bytesToBigIntLE(computeExtDataHash(extData)).toString();

  opts.onStage?.('Generating ZK withdrawal proof (~2.5s)...');
  const proved = await proveInWorker(
    {
      root,
      mintAddress: mintField,
      publicAmount: publicAmountField,
      extDataHash: extDataHashField,
      inAmount: [opts.note.amountMicro, '0'],
      inPrivateKey: [opts.keys.utxoPrivKeyV2.toString(), opts.keys.utxoPrivKeyV2.toString()],
      inBlinding: [opts.note.blinding, dummyBlinding],
      inPathIndices: [String(leafIndex), '0'],
      inPathElements: [inPathElements, Array(26).fill('0')],
      inputNullifier: [inNullifier0, inNullifier1],
      outAmount: ['0', '0'],
      outBlinding,
      outPubkey: [opts.keys.utxoPubkey, opts.keys.utxoPubkey],
      outputCommitment: outCommitments,
    },
    45_000,
  );

  const proofBytes = parseGroth16ProofToBytes(proved.proof as any);
  const signalBytes = parsePublicSignalsToBytes(proved.publicSignals!);
  const serializedProof = serializeProofAndExtData(proofBytes, signalBytes, extData);

  const { nullifier0, nullifier1, nullifier2, nullifier3 } = findNullifierPdas(
    signalBytes[3]!,
    signalBytes[4]!,
  );
  const [treeAccount] = PublicKey.findProgramAddressSync(
    [enc.encode('merkle_tree'), USDC_MINT_PK.toBytes()],
    PRIVACY_CASH_PROGRAM_ID,
  );
  const [treeTokenAccount] = PublicKey.findProgramAddressSync(
    [enc.encode('tree_token')],
    PRIVACY_CASH_PROGRAM_ID,
  );
  const [globalConfig] = PublicKey.findProgramAddressSync(
    [enc.encode('global_config')],
    PRIVACY_CASH_PROGRAM_ID,
  );
  const treeAta = deriveAtaAddress(globalConfig);

  opts.onStage?.('Relaying private USDC payout...');
  const relayRes = await opts.api.relayPrivacyWithdraw(true, {
    serializedProof: bytesToB64(serializedProof),
    treeAccount: treeAccount.toBase58(),
    nullifier0PDA: nullifier0.toBase58(),
    nullifier1PDA: nullifier1.toBase58(),
    nullifier2PDA: nullifier2.toBase58(),
    nullifier3PDA: nullifier3.toBase58(),
    treeTokenAccount: treeTokenAccount.toBase58(),
    globalConfigAccount: globalConfig.toBase58(),
    recipient: recipientPk.toBase58(),
    feeRecipientAccount: PRIVACY_CASH_FEE_RECIPIENT.toBase58(),
    extAmount: Number(extAmountNeg),
    fee: feeMicro,
    lookupTableAddress: PRIVACY_CASH_ALT_ADDRESS.toBase58(),
    treeAta: treeAta.toBase58(),
    recipientAta: recipientAta.toBase58(),
    mintAddress: USDC_MINT_PK.toBase58(),
    feeRecipientTokenAccount: feeRecipientAta.toBase58(),
  });

  await removePendingPrivacyNoteEncrypted(
    opts.note.ownerPubkey,
    opts.note.commitment,
    opts.viewingKeyBytes,
    opts.noteScope ?? 'root',
  );
  if (typeof window !== 'undefined' && window.localStorage) {
    window.localStorage.removeItem(pendingNoteStorageKey(opts.note.ownerPubkey));
  }
  return {
    signature: String(relayRes?.signature || ''),
    netUsdc: netMicro / 1_000_000,
    feeUsdc: feeMicro / 1_000_000,
  };
}

/** Deposits Shield USDC into the Privacy Cash pool (Hold in Pool for ΔN timing privacy). */
export async function depositShieldToPrivacyCash(opts: {
  amountUsdc: number;
  shieldKeypair: Keypair;
  api: PrivacyCashApiClient;
  viewingKeyBytes: Uint8Array;
  onStage?: (stage: string) => void;
}): Promise<{ note: PendingPrivacyNote; keys: PrivacyCashKeys; signature: string; indexingPending: boolean }> {
  const shieldPubkey = opts.shieldKeypair.publicKey.toBase58();
  const signWithShieldMsg = async (msg: Uint8Array) =>
    ed25519.sign(msg, opts.shieldKeypair.secretKey.slice(0, 32));
  const signWithShieldTx = async (txBase64: string) => {
    const vtx = VersionedTransaction.deserialize(b64ToBytes(txBase64));
    vtx.sign([opts.shieldKeypair]);
    return bytesToB64(vtx.serialize());
  };

  return depositUsdcToPrivacyCash({
    amountUsdc: opts.amountUsdc,
    signerPubkey: shieldPubkey,
    signMessage: signWithShieldMsg,
    signTransaction: signWithShieldTx,
    api: opts.api,
    viewingKeyBytes: opts.viewingKeyBytes,
    noteScope: 'shield',
    onStage: opts.onStage,
  });
}

/** Exits USDC from the Shield keypair through Privacy Cash to any destination (zero wallet popup). */
export async function privateCashOutFromShield(opts: {
  amountUsdc: number;
  shieldKeypair: Keypair;
  recipientPubkey: string;
  api: PrivacyCashApiClient;
  viewingKeyBytes: Uint8Array;
  onStage?: (stage: string) => void;
}): Promise<{ depositSig: string; withdrawSig: string; netUsdc: number; feeUsdc: number }> {
  const { note, keys, signature: depositSig } = await depositShieldToPrivacyCash({
    amountUsdc: opts.amountUsdc,
    shieldKeypair: opts.shieldKeypair,
    api: opts.api,
    viewingKeyBytes: opts.viewingKeyBytes,
    onStage: opts.onStage,
  });

  const wd = await withdrawNoteFromPrivacyCash({
    note,
    keys,
    recipientPubkey: opts.recipientPubkey,
    api: opts.api,
    viewingKeyBytes: opts.viewingKeyBytes,
    noteScope: 'shield',
    onStage: opts.onStage,
  });

  return {
    depositSig,
    withdrawSig: wd.signature,
    netUsdc: wd.netUsdc,
    feeUsdc: wd.feeUsdc,
  };
}
