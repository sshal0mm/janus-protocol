import * as snarkjs from 'snarkjs';
import type { CircuitSignals } from 'snarkjs';

export interface ProverRequest {
  id: string;
  type: 'fullProve';
  witnessInput: CircuitSignals;
  wasmPath?: string;
  zkeyPath?: string;
}

export interface ProverResponse {
  id: string;
  ok: boolean;
  proof?: unknown;
  publicSignals?: string[];
  proveMs?: number;
  error?: string;
}

self.onmessage = async (event: MessageEvent<ProverRequest>) => {
  const { id, type, witnessInput, wasmPath = '/circuits/transaction2.wasm', zkeyPath = '/circuits/transaction2.zkey' } =
    event.data;

  if (type !== 'fullProve') {
    self.postMessage({ id, ok: false, error: `Unsupported prover command: ${String(type)}` } satisfies ProverResponse);
    return;
  }

  const startedAt = performance.now();
  try {
    const { proof, publicSignals } = await snarkjs.groth16.fullProve(
      witnessInput,
      wasmPath,
      zkeyPath,
    );
    const proveMs = Math.round(performance.now() - startedAt);
    self.postMessage({
      id,
      ok: true,
      proof,
      publicSignals,
      proveMs,
    } satisfies ProverResponse);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    self.postMessage({
      id,
      ok: false,
      error: message,
    } satisfies ProverResponse);
  }
};
