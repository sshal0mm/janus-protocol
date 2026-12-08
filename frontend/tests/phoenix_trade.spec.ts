import { ComputeBudgetProgram, Keypair, VersionedTransaction } from '@solana/web3.js';
import { describe, expect, it } from 'vitest';
import { compileAndSign, tradeErrorText } from '../app/composables/usePhoenixTrade';

const shield = Keypair.generate();
const onboarder = Keypair.generate();
const program = Keypair.generate().publicKey.toBase58();
const build = (signers: string[]) => ({
  cu_limit: 150_000,
  context: { blockhash: Keypair.generate().publicKey.toBase58(), last_valid_block_height: 1, cu_price_micro_lamports: 83_755 },
  instructions: [
    {
      programId: program,
      keys: signers.map((pubkey) => ({ pubkey, isSigner: true, isWritable: true })),
      data: [1, 2, 3],
    },
  ],
});

function decode(b64: string) {
  return VersionedTransaction.deserialize(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
}

describe('compileAndSign', () => {
  it('puts ComputeBudget first, pays from the Shield and signs only its slot', () => {
    const tx = decode(compileAndSign(build([shield.publicKey.toBase58(), onboarder.publicKey.toBase58()]), shield));
    const keys = tx.message.staticAccountKeys.map((k) => k.toBase58());
    expect(keys[0]).toBe(shield.publicKey.toBase58());
    const programs = tx.message.compiledInstructions.map((i) => keys[i.programIdIndex]);
    expect(programs.slice(0, 2)).toEqual([ComputeBudgetProgram.programId.toBase58(), ComputeBudgetProgram.programId.toBase58()]);
    expect(programs[2]).toBe(program);
    // Shield signed; onboarder's slot is left for Phoenix.
    expect(tx.signatures.length).toBe(2);
    expect(tx.signatures[0]!.some((b) => b !== 0)).toBe(true);
    expect(tx.signatures[1]!.every((b) => b === 0)).toBe(true);
  });

  it('turns Phoenix errors into plain sentences', () => {
    expect(tradeErrorText(new Error('A supported quote or spot collateral transfer must be greater than 0'))).toMatch(/no USDC on Phoenix/);
    expect(tradeErrorText(new Error('Blockhash not found'))).toMatch(/try again/);
  });
});
