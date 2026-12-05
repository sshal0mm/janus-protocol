<script setup lang="ts">
import { onMounted, ref } from 'vue';

const gateStatus = ref('idle');

onMounted(async () => {
  if (import.meta.client) {
    const { WasmFactory } = await import('@lightprotocol/hasher.rs');
    const hasher = await WasmFactory.getInstance();
    gateStatus.value = hasher ? 'wasm-ready' : 'wasm-missing';
  }
});

async function spawnProverWorker() {
  const worker = new Worker(new URL('../workers/prover.worker.ts', import.meta.url), {
    type: 'module',
  });
  worker.terminate();
}
</script>

<template>
  <div data-testid="janus-shell" :data-gate="gateStatus" @click="spawnProverWorker">
    Janus Terminal Bootstrapping
  </div>
</template>
