<script setup lang="ts">
import MIcon from './ui/MIcon.vue';
import UiModal from './ui/UiModal.vue';

/** First time a wallet connects: what Janus is, in three points, then one button. */
defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'continue'): void }>();

// Body text as segments; `hl` parts (the fee figures) are shown in purple.
type Seg = { t: string; hl?: boolean };
const points: { icon: string; title: string; body: Seg[] }[] = [
  {
    icon: 'shield_lock',
    title: 'Your Private Trading Wallet',
    body: [
      {
        t: 'Approve once in your wallet to open a private trading wallet right in your browser (with an optional PIN lock). Only you hold the keys, and you get zero pop-ups while trading.',
      },
    ],
  },
  {
    icon: 'visibility_off',
    title: 'Untraceable Funding',
    body: [{ t: 'Deposit and cash out USDC through Privacy Cash so your trades on Phoenix and World never link back to your main wallet.' }],
  },
  {
    icon: 'payments',
    title: 'Simple, Honest Fees',
    body: [
      { t: 'Phoenix perps charge ' },
      { t: '0.035%', hl: true },
      { t: ' taker / ' },
      { t: '0.005%', hl: true },
      { t: ' maker (plus a small one-time Phoenix account setup), instant collateral unwrap costs ' },
      { t: '~0.19%', hl: true },
      { t: ', and private Privacy Cash withdrawals cost ' },
      { t: '0.35%', hl: true },
      { t: ' + ~$0.38 network rent.' },
    ],
  },
];
</script>

<template>
  <UiModal :open="open" title="Welcome to Janus" @close="emit('continue')">
    <template #icon><MIcon name="auto_awesome" :size="18" class="text-purple" /></template>
    <ul class="pts">
      <li v-for="p in points" :key="p.title">
        <span class="ic"><MIcon :name="p.icon" :size="18" fill /></span>
        <span class="tx">
          <strong>{{ p.title }}</strong>
          <span><template v-for="(s, i) in p.body" :key="i"><b v-if="s.hl" class="hl">{{ s.t }}</b><template v-else>{{ s.t }}</template></template></span>
        </span>
      </li>
    </ul>
    <button type="button" class="btn-primary go" @click="emit('continue')">Continue</button>
  </UiModal>
</template>

<style scoped>
.pts {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.pts li {
  display: flex;
  gap: 12px;
  align-items: flex-start;
}
.ic {
  flex-shrink: 0;
  width: 34px;
  height: 34px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: var(--jn-brand);
  color: #fff;
}
.tx {
  display: flex;
  flex-direction: column;
  gap: 3px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
  line-height: 1.5;
}
.tx strong {
  color: var(--jn-text);
  font-size: 15px;
}
.hl {
  color: var(--jn-brand-text);
  font-weight: 700;
}
.go {
  width: 100%;
  height: 46px;
  border-radius: 999px;
  font-weight: 700;
}
</style>
