<script setup lang="ts">
import MIcon from './ui/MIcon.vue';
import UiModal from './ui/UiModal.vue';

/**
 * Plain-English 4-step breakdown of the flow and every real mainnet fee from deposit to exit.
 */
defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void }>();

const steps = [
  {
    num: '1',
    title: 'Fund USDC privately (Privacy Cash)',
    items: [
      'Deposit USDC from your wallet: 0% fee + ~0.00001 SOL network fee.',
      'Withdraw USDC to your Shield: 0.35% + ~$0.38 relayer fee.',
      'You only need USDC. No separate SOL deposit is required.',
    ],
  },
  {
    num: '2',
    title: 'Get SOL for gas (0 SOL needed)',
    items: [
      'Inside Your Shield, swap $0.25+ of USDC into SOL (~0.02% via Jupiter Ultra).',
      'Works even when your Shield starts at 0.000000 SOL (gasless).',
      'Suggested: $0.50 (~0.008 SOL) for Predictions, or $1.00 (~0.016 SOL) for Phoenix Perps.',
    ],
  },
  {
    num: '3',
    title: 'Trade privately from your Shield',
    items: [
      'World Predictions: $1 min. ~0.0016 SOL to buy, ~0.0030 SOL to sell (first sell opens temp accounts).',
      'Jupiter Predictions: $5 min. ~0.006 SOL per trade.',
      'Phoenix Perps: ~0.010 SOL one-time account setup, then ~0.0004 SOL per trade. 0.035% taker / 0.005% maker. ~0.19% instant unwrap back to Shield.',
    ],
  },
  {
    num: '4',
    title: 'Withdraw to a fresh wallet',
    items: [
      'Send USDC or SOL to a fresh address that never touched your connected wallet.',
      'Costs ~0.00001 SOL, or ~0.002 SOL if opening the receiver USDC account for the first time.',
    ],
  },
] as const;
</script>

<template>
  <UiModal :open="open" title="Fees &amp; How Janus Works" size="md" @close="emit('close')">
    <template #icon><MIcon name="receipt_long" :size="18" class="ttl-icon" /></template>

    <ol class="guide-steps">
      <li v-for="s in steps" :key="s.num" class="guide-card">
        <span class="num">{{ s.num }}</span>
        <div class="copy">
          <strong>{{ s.title }}</strong>
          <ul>
            <li v-for="(line, i) in s.items" :key="i">{{ line }}</li>
          </ul>
        </div>
      </li>
    </ol>

    <p class="fine">Janus charges $0 platform fee. All fees go directly to Solana rent, Privacy Cash, Jupiter, World, or Phoenix.</p>
    <button type="button" class="btn-primary go" @click="emit('close')">Got It</button>
  </UiModal>
</template>

<style scoped>
.ttl-icon {
  color: #a78bfa;
}
.guide-steps {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.guide-card {
  display: flex;
  gap: 12px;
  align-items: flex-start;
  padding: 12px;
  border-radius: 14px;
  background: rgb(255 255 255 / 0.04);
}
.num {
  flex-shrink: 0;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  font-size: 12px;
  font-weight: 700;
  background: var(--jn-brand);
  color: #fff;
}
.copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 13px;
  line-height: 1.45;
  color: var(--jn-text-muted);
}
.copy strong {
  color: var(--jn-text);
  font-size: 14px;
}
.copy ul {
  margin: 0;
  padding-left: 16px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.fine {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
  color: var(--jn-text-subtle);
}
.go {
  width: 100%;
  height: 44px;
  border-radius: 12px;
  font-weight: 700;
}
</style>
