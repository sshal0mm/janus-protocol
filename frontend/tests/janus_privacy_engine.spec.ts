import { describe, expect, it } from 'vitest';
import {
  buildDomainDerivationMessage,
  deriveSessionKeypair,
  deriveViewingKeyBytes,
  formatMicroUsd,
  validateExitTarget,
} from '../app/composables/useSessionKey';
import {
  BN254_FIELD_SIZE,
  generateCsprngBlinding,
  planUtxoWithdrawals,
} from '../app/composables/usePrivacyCash';

describe('Janus Client-Side 2FA Privacy Engine', () => {
  const sigA = new Uint8Array(64).fill(11);
  const root = '42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi';
  const burner = '6wjqWWra8ombzaw6VHrG5xpQ972jCYF6bbHiFCbWmr4U';
  const fresh = 'Fc1EwQUZyTEagaDvA1utHXCcZNyG1x2PLt2DfNu1cJdH';

  it('derives identical Ghost_N deterministically with same sig + PIN + index, and isolates different PINs/indices', async () => {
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

  it('strictly separates Viewing Key bytes from Ghost_N spend seed', async () => {
    const spend = await deriveSessionKeypair(sigA, 'strong-pin-99', 'janus.app', 0);
    const vk = await deriveViewingKeyBytes(sigA, 'strong-pin-99', 'audit-2026', 'janus.app', 0);
    expect(vk).toHaveLength(32);
    expect(Array.from(vk)).not.toEqual(Array.from(spend.secretKey.slice(0, 32)));
  });

  it('forbids direct root exits and clustered exit destinations', () => {
    expect(() => validateExitTarget(root, root, [])).toThrow(/forbidden/i);
    expect(() => validateExitTarget(root, burner, [burner])).toThrow(/clustered/i);
    expect(() => validateExitTarget(root, fresh, [burner])).not.toThrow();
  });

  it('plans multi-step withdrawals when >2 UTXOs are required instead of silent isPartial truncation', () => {
    const utxos = [20_000_000n, 15_000_000n, 15_000_000n, 10_000_000n]; // total $60 across 4 notes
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
