<script setup lang="ts">
import MIcon from '../ui/MIcon.vue';
import UiModal from '../ui/UiModal.vue';

/** "What Are Perps?": the idea in four short cards and one worked example, in plain words. */
defineProps<{ open: boolean; maxLeverage: number }>();
const emit = defineEmits<{ (e: 'close'): void; (e: 'start'): void }>();

const cards = [
  {
    icon: 'swap_vert',
    title: 'Go Long or Short',
    body: 'Think a price will rise? Go long. Think it will fall? Go short. You profit either way if you call it right.',
  },
  {
    icon: 'bolt',
    title: 'Use Leverage',
    body: 'Put down margin and control a bigger position. Leverage grows your gains and your losses by the same amount.',
  },
  {
    icon: 'schedule',
    title: 'No Expiry',
    body: 'A perp never expires. A small funding payment every hour between longs and shorts keeps it close to the real price.',
  },
  {
    icon: 'shield_lock',
    title: 'Private on Janus',
    body: 'Your trade is placed from your Shield, not your wallet, so nobody can tie the position back to you.',
  },
];
</script>

<template>
  <UiModal :open="open" title="What Are Perps?" size="lg" @close="emit('close')">
    <template #icon><MIcon name="help" :size="18" class="text-purple" /></template>

    <p class="lede">
      Perpetual futures ("perps") let you trade the price of Bitcoin, Nvidia, gold and more without buying the asset itself. Up to
      {{ maxLeverage || 100 }}x leverage, around the clock.
    </p>

    <div class="cards">
      <div v-for="c in cards" :key="c.title" class="card">
        <span class="card-h"><span class="ic"><MIcon :name="c.icon" :size="17" fill /></span><strong>{{ c.title }}</strong></span>
        <p>{{ c.body }}</p>
      </div>
    </div>

    <div class="example">
      <p class="ex-h">Example</p>
      <p>
        You go <b class="up">long BTC</b> with <b>$100</b> at <b>10x</b>, a $1,000 position.
      </p>
      <div class="ex-rows">
        <span>BTC rises 5%</span><b class="up">+$50</b>
        <span>BTC falls 5%</span><b class="down">−$50</b>
        <span>BTC falls about 10%</span><b class="down">Liquidated: max loss $100</b>
      </div>
    </div>

    <button type="button" class="btn-primary start" @click="emit('start')">Start Trading</button>

    <template #legal>Perps are risky. Only trade what you can afford to lose. Fees are shown before you confirm.</template>
  </UiModal>
</template>

<style scoped>
.lede {
  margin: 0;
  color: var(--jn-text-muted);
  line-height: 1.6;
}
.cards {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.card {
  padding: 14px;
  border-radius: 14px;
  background: var(--jn-control-bg);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.card p {
  margin: 0;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
  line-height: 1.5;
}
.ic {
  flex-shrink: 0;
  width: 30px;
  height: 30px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: var(--jn-brand);
  color: #fff;
}
.card-h {
  display: flex;
  align-items: center;
  gap: 10px;
}
.example {
  padding: 14px 16px;
  border-radius: 14px;
  background: var(--jn-brand-tint);
  border: 1px solid var(--jn-brand-tint-edge);
}
.example p {
  margin: 0 0 10px;
  font-size: var(--jn-text-sm);
}
.ex-h {
  font-size: 11px !important;
  font-weight: 700;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--jn-brand-text);
  margin-bottom: 6px !important;
}
.ex-rows {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 6px 16px;
  font-size: var(--jn-text-sm);
  color: var(--jn-text-muted);
}
.ex-rows b {
  text-align: right;
}
.up {
  color: #22c55e;
}
.down {
  color: #ef4444;
}
.start {
  width: 100%;
  height: 46px;
  border-radius: 999px;
  font-weight: 700;
}
@media (max-width: 560px) {
  .cards {
    grid-template-columns: 1fr;
  }
}
</style>
