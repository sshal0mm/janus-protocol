import { ed25519 } from '@noble/curves/ed25519.js';
import { Keypair, MessageV0, PublicKey, TransactionInstruction, VersionedTransaction } from '@solana/web3.js';
import { describe, expect, it } from 'vitest';
import {
  buildAndSignViewingEnvelope,
  buildDomainDerivationMessage,
  deriveSessionKeypair,
  deriveViewingKeyBytes,
  deriveViewingKeyFromEntropy,
  formatMicroUsd,
  toHex,
  validateExitTarget,
  type ActiveJanusVault,
} from '../app/composables/useSessionKey';
import {
  BN254_FIELD_SIZE,
  generateCsprngBlinding,
  planUtxoWithdrawals,
} from '../app/composables/usePrivacyCash';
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
    expect(() => validateExitTarget(root, root, [])).toThrow(/forbidden/i);
    expect(() => validateExitTarget(root, burner, [burner])).toThrow(/clustered/i);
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

  it('generates distinct 248-bit CSPRNG blinding factors strictly below BN254 FIELD_SIZE', () => {
    const b1 = generateCsprngBlinding();
    const b2 = generateCsprngBlinding();
    expect(b1).not.toBe(b2);
    expect(b1 < BN254_FIELD_SIZE).toBe(true);
    expect(b2 < BN254_FIELD_SIZE).toBe(true);
  });

  it('formats 1e6 micro-USD numbers cleanly', () => {
    expect(formatMicroUsd('105130110000000')).toBe('$105.13M');
    expect(formatMicroUsd(50_000_000)).toBe('$50.00');
    expect(formatMicroUsd(-14_250_000)).toBe('-$14.25');
  });
});
