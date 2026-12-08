import { ed25519 } from '@noble/curves/ed25519.js';
import { Keypair, MessageV0, PublicKey, TransactionInstruction, VersionedTransaction } from '@solana/web3.js';
import { describe, expect, it } from 'vitest';
import {
  JANUS_GUARD_PROGRAM_ID,
  NOTES_BACKUP_SCHEMA,
  buildAnchorReceiptIx,
  buildAndSignViewingEnvelope,
  buildAssertExitUnlinkabilityIx,
  buildDomainDerivationMessage,
  decryptNotesBackup,
  deriveSessionKeypair,
  deriveViewingKeyBytes,
  deriveViewingKeyFromEntropy,
  encryptNotesBackup,
  formatMicroUsd,
  toHex,
  validateExitTarget,
  weakPinReason,
} from '../app/composables/useSessionKey';
import type { ActiveJanusVault } from '../app/composables/walletState';
import {
  BN254_FIELD_SIZE,
  generateCsprngBlinding,
  generateMtuSafeUtxoBlinding,
  planUtxoWithdrawals,
} from '../app/composables/usePrivacyCash';
import {
  PRIVACY_CASH_FEE_RECIPIENT,
  USDC_MINT_PK,
  bytesToBigIntBE,
  computeExtDataHash,
  decryptUtxoV2,
  derivePrivacyCashKeysFromSignature,
  encryptUtxoV2,
  parseGroth16ProofToBytes,
  parsePublicSignalsToBytes,
  addPendingPrivacyNoteEncrypted,
  removePendingPrivacyNoteEncrypted,
  readPendingPrivacyNotesEncrypted,
  submitDepositWithPrePersist,
  reconcileUnconfirmedNote,
  checkNoteAlreadySpent,
  encryptedNoteStorageKey,
  pendingNoteStorageKey,
  serializeProofAndExtData,
} from '../app/composables/usePrivacyCashFlow';
import { signBase64TxWithKeypair } from '../app/composables/useSolanaWallet';

describe('Janus Client-Side 2FA Privacy Engine', () => {
  const sigA = new Uint8Array(64).fill(11);
  const root = '42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi';
  const burner = '6wjqWWra8ombzaw6VHrG5xpQ972jCYF6bbHiFCbWmr4U';
  const fresh = 'Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH';

  it('derives identical Janus Vault keypairs deterministically with same sig + PIN + index, and isolates different PINs/indices', async () => {
    const msg = new TextDecoder().decode(buildDomainDerivationMessage('janus.app', 'mainnet-beta', 0));
    expect(msg).toContain('Domain: janus.app');
    expect(msg).toContain('Cluster: mainnet-beta');

    const k1 = await deriveSessionKeypair(sigA, 'strong-pin-99', 'janus.app', 0);
    const k2 = await deriveSessionKeypair(sigA, 'strong-pin-99', 'janus.app', 0);
    const kDifferentPin = await deriveSessionKeypair(sigA, 'other-pin-42', 'janus.app', 0);
    const kDifferentIndex = await deriveSessionKeypair(sigA, 'strong-pin-99', 'janus.app', 1);

    expect(k1.publicKey.toBase58()).toBe(k2.publicKey.toBase58());
    expect(k1.publicKey.toBase58()).not.toBe(kDifferentPin.publicKey.toBase58());
    expect(k1.publicKey.toBase58()).not.toBe(kDifferentIndex.publicKey.toBase58());

    await expect(deriveSessionKeypair(sigA, '123', 'janus.app', 0)).rejects.toThrow();
  });

  it('matches Rust janus_core::derive_viewing_key HKDF-SHA256 output byte-for-byte and isolates from spend seed', async () => {
    const rustParityHex = 'a935e9b1687eaf4600f365ec6a8812ee9f7e98cad073fc341e39df2d21e313e8';
    const vkParity = await deriveViewingKeyFromEntropy(
      new Uint8Array(32).fill(0x42),
      'mainnet-beta',
      0,
      'audit-2026',
    );
    expect(toHex(vkParity)).toBe(rustParityHex);

    const spend = await deriveSessionKeypair(sigA, 'strong-pin-99', 'janus.app', 0);
    const vk = await deriveViewingKeyBytes(sigA, 'strong-pin-99', 'audit-2026', 'janus.app', 0);
    expect(vk).toHaveLength(32);
    expect(Array.from(vk)).not.toEqual(Array.from(spend.secretKey.slice(0, 32)));
  });

  it('encrypts XChaCha20-Poly1305 and Ed25519-attests a real Viewing Key envelope client-side', async () => {
    const kp = await deriveSessionKeypair(sigA, 'strong-pin-99', 'janus.app', 0);
    const vkBytes = await deriveViewingKeyBytes(sigA, 'strong-pin-99', 'audit-2026', 'janus.app', 0);
    const vault: ActiveJanusVault = {
      index: 0,
      domain: 'janus.app',
      cluster: 'mainnet-beta',
      pubkey: kp.publicKey.toBase58(),
      keypair: kp,
      viewingKeyBytes: vkBytes,
      viewingKeyHex: toHex(vkBytes),
      derivedAtUnix: 1_796_500_000,
    };
    const env = await buildAndSignViewingEnvelope({
      vault,
      rootWallet: root,
      exitRecipient: fresh,
      venue: 'jupiter_perps',
      depositedUsdcMicro: 50_000_000,
      realizedPnlUsdcMicro: 5_000_000,
      feesPaidUsdcMicro: 300_000,
      netExitUsdcMicro: 54_700_000,
      associationSetRootHex: '0b'.repeat(32),
      txSignatures: ['5sigExample'],
    });
    expect(env.schema).toBe('janus.viewing_key.v2.xchacha20poly1305');
    expect(env.commitment_hash_hex).toHaveLength(64);
    const commitBytes = Uint8Array.from(Buffer.from(env.commitment_hash_hex, 'hex'));
    const sigBytes = Uint8Array.from(Buffer.from(env.ed25519_signature_b64, 'base64'));
    expect(ed25519.verify(sigBytes, commitBytes, kp.publicKey.toBytes())).toBe(true);

    await expect(
      buildAndSignViewingEnvelope({
        vault,
        rootWallet: root,
        exitRecipient: fresh,
        venue: 'phoenix_eternal',
        depositedUsdcMicro: 5_000_000,
        realizedPnlUsdcMicro: 0,
        feesPaidUsdcMicro: 0,
        netExitUsdcMicro: 5_000_000,
        associationSetRootHex: '',
        txSignatures: [],
      }),
    ).rejects.toThrow(/association-set root/i);
  });

  it('surfaces VersionedTransaction signing mismatch loudly instead of falling back to legacy Transaction.from', () => {
    const feePayer = Keypair.generate();
    const wrongSigner = Keypair.generate();
    const msgV0 = new MessageV0({
      header: { numRequiredSignatures: 1, numReadonlySignedAccounts: 0, numReadonlyUnsignedAccounts: 1 },
      staticAccountKeys: [feePayer.publicKey, PublicKey.default],
      recentBlockhash: '11111111111111111111111111111111',
      compiledInstructions: [
        new TransactionInstruction({ keys: [], programId: PublicKey.default, data: Buffer.alloc(0) }) as any,
      ].map(() => ({ programIdIndex: 1, accountKeyIndexes: [], data: new Uint8Array(0) })),
      addressTableLookups: [],
    });
    const vtx = new VersionedTransaction(msgV0);
    const b64 = Buffer.from(vtx.serialize()).toString('base64');
    expect(() => signBase64TxWithKeypair(b64, wrongSigner, false)).toThrow(/signer|cannot sign/i);
  });

  it('forbids direct root exits and clustered exit destinations', () => {
    expect(() => validateExitTarget(root, root, [])).toThrow(/Use a fresh wallet.*links them on-chain/i);
    expect(() => validateExitTarget(root, burner, [burner])).toThrow(/already linked to your connected wallet/i);
    expect(() => validateExitTarget(root, fresh, [burner])).not.toThrow();
  });

  it('plans multi-step withdrawals when >2 UTXOs are required instead of silent isPartial truncation', () => {
    const utxos = [20_000_000n, 15_000_000n, 15_000_000n, 10_000_000n];
    const plan = planUtxoWithdrawals(utxos, 50_000_000n);
    expect(plan.requiresConsolidation).toBe(true);
    expect(plan.shortfall).toBe(0n);
    expect(plan.steps.length).toBe(2);
    expect(plan.steps[0]!.grossAmount + plan.steps[1]!.grossAmount).toBe(50_000_000n);
    expect(plan.steps[0]!.inputs.length).toBe(2);
  });

  it('matches Privacy Cash V2 key derivation, AES-GCM envelope, Borsh extDataHash, and proof serialization', async () => {
    const sig = new Uint8Array(64).fill(7);
    const keys = derivePrivacyCashKeysFromSignature(sig, (arr) => arr.join(':'));
    expect(keys.encryptionKeyV2).toHaveLength(32);
    expect(keys.utxoPrivKeyV2 > 0n && keys.utxoPrivKeyV2 < BN254_FIELD_SIZE).toBe(true);

    const enc1 = await encryptUtxoV2(keys.encryptionKeyV2, {
      amountMicro: '5100000',
      blinding: '123456789',
      index: 109800,
      mintAddress: USDC_MINT_PK.toBase58(),
    });
    expect(Array.from(enc1.slice(0, 8))).toEqual([0, 0, 0, 0, 0, 0, 0, 2]);
    const dec1 = await decryptUtxoV2(keys.encryptionKeyV2, enc1);
    expect(dec1.amountMicro).toBe('5100000');
    expect(dec1.blinding).toBe('123456789');
    expect(dec1.index).toBe(109800);

    const enc2 = await encryptUtxoV2(keys.encryptionKeyV2, {
      amountMicro: '0',
      blinding: '987654321',
      index: 109801,
      mintAddress: USDC_MINT_PK.toBase58(),
    });
    const hash1 = computeExtDataHash({
      recipient: PRIVACY_CASH_FEE_RECIPIENT,
      extAmount: 5_100_000n,
      encryptedOutput1: enc1,
      encryptedOutput2: enc2,
      fee: 0n,
      feeRecipient: PRIVACY_CASH_FEE_RECIPIENT,
      mintAddress: USDC_MINT_PK,
    });
    expect(hash1).toHaveLength(32);

    const fakeProof = parseGroth16ProofToBytes({
      pi_a: ['1', '2'],
      pi_b: [['3', '4'], ['5', '6']],
      pi_c: ['7', '8'],
    });
    // Reversed [c0, c1] => [c1, c0] in big-endian
    expect(bytesToBigIntBE(fakeProof.proofB.slice(0, 32))).toBe(4n);
    expect(bytesToBigIntBE(fakeProof.proofB.slice(32, 64))).toBe(3n);

    const signals = parsePublicSignalsToBytes(['1', '2', '3', '4', '5', '6', '7']);
    const ixData = serializeProofAndExtData(fakeProof, signals, {
      extAmount: -4_700_000n,
      fee: 390_000n,
      encryptedOutput1: enc1,
      encryptedOutput2: enc2,
    });
    expect(ixData).toHaveLength(8 + 64 + 128 + 64 + 7 * 32 + 8 + 8 + 4 + enc1.length + 4 + enc2.length);
  });

  it('generates distinct 248-bit CSPRNG blinding factors strictly below BN254 FIELD_SIZE', () => {
    const b1 = generateCsprngBlinding();
    const b2 = generateCsprngBlinding();
    expect(b1).not.toBe(b2);
    expect(b1 < BN254_FIELD_SIZE).toBe(true);
    expect(b2 < BN254_FIELD_SIZE).toBe(true);
  });

  it('generates 96-bit MTU-safe UTXO blindings keeping serialized transact_spl data <= 760 bytes', async () => {
    const b1 = generateMtuSafeUtxoBlinding();
    const b2 = generateMtuSafeUtxoBlinding();
    expect(b1).not.toBe(b2);
    expect(b1 < (1n << 96n)).toBe(true);
    expect(b1.toString().length).toBeLessThanOrEqual(29);
    const encKey = crypto.getRandomValues(new Uint8Array(32));
    const enc1 = await encryptUtxoV2(encKey, {
      amountMicro: '2140000',
      blinding: b1.toString(),
      index: 109900,
      mintAddress: USDC_MINT_PK.toBase58(),
    });
    const enc2 = await encryptUtxoV2(encKey, {
      amountMicro: '0',
      blinding: b2.toString(),
      index: 109901,
      mintAddress: USDC_MINT_PK.toBase58(),
    });
    const ixData = serializeProofAndExtData(
      { proofA: new Uint8Array(64), proofB: new Uint8Array(128), proofC: new Uint8Array(64) },
      Array.from({ length: 7 }, () => new Uint8Array(32)),
      { extAmount: 2_140_000n, fee: 0n, encryptedOutput1: enc1, encryptedOutput2: enc2 },
    );
    expect(ixData.length).toBeLessThanOrEqual(760);
  });

  it('persists multiple unspent Privacy Cash notes per owner encrypted without overwriting', async () => {
    const store = new Map<string, string>();
    (globalThis as any).window = {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => { store.set(k, v); },
        removeItem: (k: string) => { store.delete(k); },
      },
    };
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const owner = '2yJpvykzisFt2FbVPX54KSxwPswwgVytZhmBV6xrqAu1';
    const noteA = {
      ownerPubkey: owner,
      amountMicro: '5000000',
      blinding: '111',
      index: 109800,
      mintAddress: USDC_MINT_PK.toBase58(),
      commitment: 'commA',
      encryptedHex: 'aabbcc',
      depositSignature: 'sigA',
      createdAtUnix: 1796500000,
    };
    const noteB = { ...noteA, commitment: 'commB', blinding: '222', encryptedHex: 'ddeeff', index: 109805 };
    await addPendingPrivacyNoteEncrypted(noteA, vk, 'root');
    await addPendingPrivacyNoteEncrypted(noteB, vk, 'root');
    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(2);
    await removePendingPrivacyNoteEncrypted(owner, 'commA', vk, 'root');
    const rem = await readPendingPrivacyNotesEncrypted(owner, vk, 'root');
    expect(rem).toHaveLength(1);
    expect(rem[0]!.blinding).toBe('222');
    delete (globalThis as any).window;
  });

  it('formats 1e6 micro-USD numbers cleanly', () => {
    expect(formatMicroUsd('105130110000000')).toBe('$105.13M');
    expect(formatMicroUsd(50_000_000)).toBe('$50.00');
    expect(formatMicroUsd(-14_250_000)).toBe('-$14.25');
  });

  it('builds janus-guard Tag 2 AssertExitUnlinkability ix with salted hashes and zero plaintext root bytes', async () => {
    const shield = Keypair.generate().publicKey;
    const root = new PublicKey('JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa');
    const tokenProg = new PublicKey('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA');
    const ataProg = new PublicKey('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL');
    const [rootAta] = PublicKey.findProgramAddressSync(
      [root.toBytes(), tokenProg.toBytes(), USDC_MINT_PK.toBytes()],
      ataProg,
    );
    const salt = new Uint8Array(32);
    salt.fill(0x5a);

    const ix = await buildAssertExitUnlinkabilityIx({
      sessionSigner: shield,
      rootPubkey: root,
      salt,
    });

    expect(ix.programId.toBase58()).toBe(JANUS_GUARD_PROGRAM_ID);
    expect(JANUS_GUARD_PROGRAM_ID).toBe('JANUsAZbknVW8HVNfNbsYahY7PM37vGpfT4Yb21dJBwf');
    expect(ix.keys).toHaveLength(2);
    expect(ix.keys[0]!.pubkey.equals(shield)).toBe(true);
    expect(ix.keys[0]!.isSigner).toBe(true);
    expect(ix.keys[0]!.isWritable).toBe(false);
    expect(ix.keys[1]!.pubkey.toBase58()).toBe('Sysvar1nstructions1111111111111111111111111');
    expect(ix.keys[1]!.isSigner).toBe(false);
    expect(ix.keys[1]!.isWritable).toBe(false);

    const data = new Uint8Array(ix.data);
    expect(data).toHaveLength(98);
    expect(data[0]).toBe(2);
    expect(data.slice(1, 33)).toEqual(salt);
    expect(data[33]).toBe(2);

    const sha256Salted = async (k: Uint8Array) => {
      const pre = new Uint8Array(64);
      pre.set(salt, 0);
      pre.set(k, 32);
      return new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', pre));
    };
    expect(data.slice(34, 66)).toEqual(await sha256Salted(root.toBytes()));
    expect(data.slice(66, 98)).toEqual(await sha256Salted(rootAta.toBytes()));

    const containsBytes = (haystack: Uint8Array, needle: Uint8Array) => {
      for (let i = 0; i <= haystack.length - needle.length; i++) {
        let match = true;
        for (let j = 0; j < needle.length; j++) {
          if (haystack[i + j] !== needle[j]) {
            match = false;
            break;
          }
        }
        if (match) return true;
      }
      return false;
    };
    expect(containsBytes(data, root.toBytes())).toBe(false);
    expect(containsBytes(data, rootAta.toBytes())).toBe(false);
  });

  it('encrypts note backups with zero plaintext addresses or blindings and blocks wrong Shield keys', async () => {
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const wrongVk = crypto.getRandomValues(new Uint8Array(32));
    const sampleNotes = [
      {
        ownerPubkey: 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa',
        amountMicro: '5000000',
        blinding: 'super_secret_blinding_987654321',
        index: 109812,
        mintAddress: USDC_MINT_PK.toBase58(),
        commitment: 'comm_secret_abc123',
        encryptedHex: 'deadbeef01',
        depositSignature: '63zNtog5W6tAQhaFbYDqoJSncUF7xGBNtZDARW7kWCqhm',
        createdAtUnix: 1796500000,
      },
    ];

    const encEnv = await encryptNotesBackup(sampleNotes, vk, 'root');
    const serialized = JSON.stringify(encEnv);
    expect(encEnv.schema).toBe(NOTES_BACKUP_SCHEMA);
    expect(encEnv.version).toBe(3);
    expect(encEnv.scope).toBe('root');
    expect(serialized).not.toContain('JAnuSCo5');
    expect(serialized).not.toContain('super_secret_blinding_987654321');
    expect(serialized).not.toContain('comm_secret_abc123');
    expect(serialized).not.toContain('63zNtog5');
    expect(serialized).not.toContain('5000000');

    const restored = await decryptNotesBackup(encEnv, vk);
    expect(restored).toEqual(sampleNotes);
    await expect(decryptNotesBackup(encEnv, wrongVk)).rejects.toThrow();
  });

  it('builds janus-guard Tag 1 AnchorReceipt PDA ix with 82-byte payload and deterministic seed', () => {
    const shield = Keypair.generate().publicKey;
    const commitHex = '11'.repeat(32);
    const rootHex = '22'.repeat(32);
    const nonce = 42n;

    const { ix, receiptPda } = buildAnchorReceiptIx({
      sessionSigner: shield,
      nonce,
      commitmentHashHex: commitHex,
      associationSetRootHex: rootHex,
      venueId: 1,
      issuedAtUnix: 1796700000,
    });

    expect(ix.programId.toBase58()).toBe(JANUS_GUARD_PROGRAM_ID);
    expect(ix.keys).toHaveLength(3);
    expect(ix.keys[0]!.pubkey.equals(shield)).toBe(true);
    expect(ix.keys[0]!.isSigner).toBe(true);
    expect(ix.keys[0]!.isWritable).toBe(true);
    expect(ix.keys[1]!.pubkey.equals(receiptPda)).toBe(true);
    expect(ix.keys[1]!.isWritable).toBe(true);
    expect(ix.keys[2]!.pubkey.toBase58()).toBe('11111111111111111111111111111111');

    const data = new Uint8Array(ix.data);
    expect(data).toHaveLength(82);
    expect(data[0]).toBe(1);
    const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
    expect(view.getBigUint64(1, true)).toBe(42n);
    expect(Buffer.from(data.slice(9, 41)).toString('hex')).toBe(commitHex);
    expect(Buffer.from(data.slice(41, 73)).toString('hex')).toBe(rootHex);
    expect(data[73]).toBe(1);
    expect(view.getBigInt64(74, true)).toBe(1796700000n);
  });

  it('encrypts pending Privacy Cash notes in localStorage with XChaCha20-Poly1305 and scrubs legacy plaintext v2', async () => {
    const store = new Map<string, string>();
    (globalThis as any).window = {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => {
          store.set(k, v);
        },
        removeItem: (k: string) => {
          store.delete(k);
        },
      },
    };
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const owner = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
    const legacyNote = {
      ownerPubkey: owner,
      amountMicro: '5000000',
      blinding: 'legacy_secret_blinding_111',
      index: 109800,
      mintAddress: USDC_MINT_PK.toBase58(),
      commitment: 'comm_legacy',
      encryptedHex: 'aabbcc',
      depositSignature: 'sigLegacySecret',
      createdAtUnix: 1796500000,
    };
    store.set(pendingNoteStorageKey(owner), JSON.stringify([legacyNote]));
    expect(store.has(pendingNoteStorageKey(owner))).toBe(true);

    const newNote = {
      ...legacyNote,
      commitment: 'comm_new',
      blinding: 'new_secret_blinding_222',
      encryptedHex: 'ddeeff',
      depositSignature: 'sigNewSecret',
      index: 109802,
    };
    await addPendingPrivacyNoteEncrypted(newNote, vk, 'root');

    // Legacy plaintext v2 key must be scrubbed and v3 storage must contain zero plaintext secrets.
    expect(store.has(pendingNoteStorageKey(owner))).toBe(false);
    const rawV3 = store.get(encryptedNoteStorageKey(owner)) ?? '';
    expect(rawV3).toContain(NOTES_BACKUP_SCHEMA);
    expect(rawV3).not.toContain('legacy_secret_blinding_111');
    expect(rawV3).not.toContain('new_secret_blinding_222');
    expect(rawV3).not.toContain('comm_legacy');
    expect(rawV3).not.toContain('sigNewSecret');
    expect(rawV3).not.toContain(owner);

    const loaded = await readPendingPrivacyNotesEncrypted(owner, vk, 'root');
    expect(loaded).toHaveLength(2);
    expect(loaded.map((n) => n.commitment).sort()).toEqual(['comm_legacy', 'comm_new']);
    delete (globalThis as any).window;
  });

  it('enforces compulsory 6+ character PIN so a phished wallet signature alone cannot derive spend keys', async () => {
    await expect(deriveSessionKeypair(sigA, '', 'janus.app', 0)).rejects.toThrow(/at least 6 characters/i);
    await expect(deriveSessionKeypair(sigA, '12345', 'janus.app', 0)).rejects.toThrow(/at least 6 characters/i);
    const kp = await deriveSessionKeypair(sigA, '123456', 'janus.app', 0);
    expect(kp.publicKey.toBase58()).toHaveLength(44);
  });

  it('rejects common, repeated and sequential PINs when one is first chosen, without locking out existing PINs', async () => {
    for (const weak of ['123456', '000000', '111111', '654321', '121212', 'abcabc', 'abcdef', 'qwerty', 'password', ' Janus123 ', '987654']) {
      expect(weakPinReason(weak), weak).not.toBeNull();
    }
    for (const ok of ['tide-49k', '583920', 'm00nrise', 'sol4ever!']) {
      expect(weakPinReason(ok), ok).toBeNull();
    }
    expect(weakPinReason('12345')).toMatch(/at least 6/i);
    // Derivation itself still accepts an older weak PIN so funded Shields stay unlockable.
    const legacy = await deriveSessionKeypair(sigA, '123456', 'janus.app', 0);
    expect(legacy.publicKey.toBase58().length).toBeGreaterThan(30);
  });

  it('pre-persists unconfirmed Privacy Cash note before relay and keeps it on timeout/502 error', async () => {
    const store = new Map<string, string>();
    (globalThis as any).window = {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => { store.set(k, v); },
        removeItem: (k: string) => { store.delete(k); },
      },
    };
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const owner = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
    const baseNote = {
      ownerPubkey: owner,
      amountMicro: '2140000',
      blinding: '123456789012',
      index: 109910,
      mintAddress: USDC_MINT_PK.toBase58(),
      commitment: 'comm_prepersist_1',
      encryptedHex: 'aabbcc11',
      depositSignature: '',
      createdAtUnix: 1796750000,
    };

    let sawSavedBeforeRelayReject = false;
    await expect(
      submitDepositWithPrePersist({
        note: baseNote,
        signedTransaction: 'dGVzdA==',
        viewingKeyBytes: vk,
        noteScope: 'root',
        api: {
          relayPrivacyDeposit: async () => {
            const during = await readPendingPrivacyNotesEncrypted(owner, vk, 'root');
            sawSavedBeforeRelayReject = during.length === 1 && during[0]?.unconfirmed === true;
            const err: any = new Error('Request timed out after 85s');
            err.status = 0;
            throw err;
          },
        },
      }),
    ).rejects.toThrow(/timed out/i);

    expect(sawSavedBeforeRelayReject).toBe(true);
    const afterErr = await readPendingPrivacyNotesEncrypted(owner, vk, 'root');
    expect(afterErr).toHaveLength(1);
    expect(afterErr[0]?.unconfirmed).toBe(true);

    const ok = await submitDepositWithPrePersist({
      note: baseNote,
      signedTransaction: 'dGVzdA==',
      viewingKeyBytes: vk,
      noteScope: 'root',
      api: { relayPrivacyDeposit: async () => ({ signature: '5ConfirmedSig' }) },
    });
    expect(ok.signature).toBe('5ConfirmedSig');
    const afterOk = await readPendingPrivacyNotesEncrypted(owner, vk, 'root');
    expect(afterOk).toHaveLength(1);
    expect(afterOk[0]?.unconfirmed).toBeUndefined();
    expect(afterOk[0]?.depositSignature).toBe('5ConfirmedSig');
    delete (globalThis as any).window;
  });

  it('drops pre-persisted note when relay rejects pre-broadcast with HTTP 400 or 403', async () => {
    const store = new Map<string, string>();
    (globalThis as any).window = {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => { store.set(k, v); },
        removeItem: (k: string) => { store.delete(k); },
      },
    };
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const owner = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
    await expect(
      submitDepositWithPrePersist({
        note: {
          ownerPubkey: owner,
          amountMicro: '2140000',
          blinding: '123456789012',
          index: 109911,
          mintAddress: USDC_MINT_PK.toBase58(),
          commitment: 'comm_ofac_reject',
          encryptedHex: 'ddeeff22',
          depositSignature: '',
          createdAtUnix: 1796750000,
        },
        signedTransaction: 'dGVzdA==',
        viewingKeyBytes: vk,
        noteScope: 'root',
        api: {
          relayPrivacyDeposit: async () => {
            const err: any = new Error('OFAC sanctioned');
            err.status = 403;
            throw err;
          },
        },
      }),
    ).rejects.toThrow(/OFAC/i);

    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(0);
    delete (globalThis as any).window;
  });

  it('guards unconfirmed dismiss until blockhash expires and promotes indexed notes', async () => {
    const store = new Map<string, string>();
    (globalThis as any).window = {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => { store.set(k, v); },
        removeItem: (k: string) => { store.delete(k); },
      },
    };
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const owner = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
    const unconfirmedNote = {
      ownerPubkey: owner,
      amountMicro: '2140000',
      blinding: '123456789012',
      index: 109912,
      mintAddress: USDC_MINT_PK.toBase58(),
      commitment: 'comm_guard_dismiss',
      encryptedHex: 'aabbcc99',
      depositSignature: '',
      createdAtUnix: 1000,
      unconfirmed: true,
    };
    await addPendingPrivacyNoteEncrypted(unconfirmedNote, vk, 'root');

    // Inside 600s window and not indexed: refuses deletion.
    const tooEarly = await reconcileUnconfirmedNote({
      note: unconfirmedNote,
      viewingKeyBytes: vk,
      noteScope: 'root',
      deleteIfExpired: true,
      nowUnix: 1050,
      api: { checkPrivacyUtxoIndexed: async () => ({ exists: false }) },
    });
    expect(tooEarly).toEqual({ status: 'too_recent', waitSeconds: 550 });
    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(1);

    // If check throws, note stays saved.
    await expect(
      reconcileUnconfirmedNote({
        note: unconfirmedNote,
        viewingKeyBytes: vk,
        noteScope: 'root',
        deleteIfExpired: true,
        nowUnix: 1700,
        api: { checkPrivacyUtxoIndexed: async () => { throw new Error('rpc down'); } },
      }),
    ).rejects.toThrow(/rpc down/i);
    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(1);

    // If indexed in pool, promotes to confirmed instead of deleting even with deleteIfExpired: true.
    const promoted = await reconcileUnconfirmedNote({
      note: unconfirmedNote,
      viewingKeyBytes: vk,
      noteScope: 'root',
      deleteIfExpired: true,
      nowUnix: 1700,
      api: { checkPrivacyUtxoIndexed: async () => ({ exists: true }) },
    });
    expect(promoted).toEqual({ status: 'confirmed' });
    const afterPromote = await readPendingPrivacyNotesEncrypted(owner, vk, 'root');
    expect(afterPromote).toHaveLength(1);
    expect(afterPromote[0]?.unconfirmed).toBeUndefined();

    // Past 600s window and genuinely absent: deletes cleanly.
    await addPendingPrivacyNoteEncrypted(unconfirmedNote, vk, 'root');
    const dismissed = await reconcileUnconfirmedNote({
      note: unconfirmedNote,
      viewingKeyBytes: vk,
      noteScope: 'root',
      deleteIfExpired: true,
      nowUnix: 1700,
      api: { checkPrivacyUtxoIndexed: async () => ({ exists: false }) },
    });
    expect(dismissed).toEqual({ status: 'dismissed' });
    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(0);
    delete (globalThis as any).window;
  });

  it('removes stale pending notes automatically when checkPrivacyNullifiers reports spent', async () => {
    const store = new Map<string, string>();
    (globalThis as any).window = {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => { store.set(k, v); },
        removeItem: (k: string) => { store.delete(k); },
      },
    };
    const vk = crypto.getRandomValues(new Uint8Array(32));
    const owner = 'JAnuSCo5fMT9qGeTrnbY5GNqVWB8w2FXddZdkr3rWxfa';
    const note = {
      ownerPubkey: owner,
      amountMicro: '2140000',
      blinding: '123456789012',
      index: 109913,
      mintAddress: USDC_MINT_PK.toBase58(),
      commitment: '999999999',
      encryptedHex: '11223344',
      depositSignature: '5SigSpent',
      createdAtUnix: 1796750000,
    };
    await addPendingPrivacyNoteEncrypted(note, vk, 'root');
    const mockPoseidon = (arr: string[]) => String(arr.join(':').length * 1000 + 7);
    const keys = { encryptionKeyV2: vk, utxoPrivKeyV2: 42n, utxoPubkey: '12345' };

    const notSpent = await checkNoteAlreadySpent({
      note,
      leafIndex: 109913,
      keys,
      poseidonHash: mockPoseidon,
      viewingKeyBytes: vk,
      noteScope: 'root',
      api: { checkPrivacyNullifiers: async () => ({ spent: [false, false] }) },
    });
    expect(notSpent).toBe(false);
    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(1);

    const spent = await checkNoteAlreadySpent({
      note,
      leafIndex: 109913,
      keys,
      poseidonHash: mockPoseidon,
      viewingKeyBytes: vk,
      noteScope: 'root',
      api: { checkPrivacyNullifiers: async () => ({ spent: [true, false] }) },
    });
    expect(spent).toBe(true);
    expect(await readPendingPrivacyNotesEncrypted(owner, vk, 'root')).toHaveLength(0);
    delete (globalThis as any).window;
  });
});
