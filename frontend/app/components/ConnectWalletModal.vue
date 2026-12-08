<script setup lang="ts">
import { ArrowUpRight, Loader2, Play, Wallet } from 'lucide-vue-next';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { onWalletsChanged, useSolanaWallet, type WalletOption } from '../composables/useSolanaWallet';
import { useJudgeDemo } from '../composables/useJudgeDemo';
import { useToast } from '../composables/useToast';
import { magicEnabled } from '../composables/useMagic';
import UiModal from './ui/UiModal.vue';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'close'): void; (e: 'connected', pubkey: string): void }>();

const { detectWalletOptions, connect, connectMagic, connecting, walletError } = useSolanaWallet();
const { startJudgeDemo } = useJudgeDemo();
const toast = useToast();
const demoStarting = ref(false);

async function onStartJudgeDemo() {
  if (demoStarting.value || connecting.value) return;
  demoStarting.value = true;
  try {
    const pk = await startJudgeDemo();
    toast.success('Instant Demo Active ($0 · Simulated)', 'Private wallet + live Phoenix & World books. 19 mainnet proofs live in /proof.');
    emit('connected', pk);
    emit('close');
  } finally {
    demoStarting.value = false;
  }
}

// Email / Google sign-in through Magic: a Solana wallet without installing anything.
const magicOn = magicEnabled();
const email = ref('');
async function onMagic(method: { email: string } | { google: true }) {
  pendingId.value = 'email' in method ? 'magic-email' : 'magic-google';
  try {
    const pk = await connectMagic(method);
    emit('connected', pk);
    emit('close');
  } catch {
    // Shown via walletError.
  } finally {
    pendingId.value = null;
  }
}

const wallets = ref<WalletOption[]>([]);
const pendingId = ref<string | null>(null);

// Icons that failed to load fall back to a lettermark instead of a broken image.
const brokenIcons = ref(new Set<string>());
function markBroken(id: string) {
  brokenIcons.value = new Set(brokenIcons.value).add(id);
}

// Detect on open, and keep listening while open: extensions register asynchronously,
// so a wallet (and its icon) can appear a moment after the modal does.
let stopListening: (() => void) | null = null;
watch(
  () => props.open,
  (isOpen) => {
    stopListening?.();
    stopListening = null;
    if (isOpen) {
      wallets.value = detectWalletOptions();
      stopListening = onWalletsChanged(() => (wallets.value = detectWalletOptions()));
    }
  },
  { immediate: true },
);
onBeforeUnmount(() => stopListening?.());

const installedWallets = computed(() => wallets.value.filter((w) => w.installed));
const moreWallets = computed(() => wallets.value.filter((w) => !w.installed));

async function onSelectWallet(w: WalletOption) {
  pendingId.value = w.id;
  try {
    const pk = await connect(w.id);
    emit('connected', pk);
    emit('close');
  } catch {
    // Error captured in walletError ref cleanly.
  } finally {
    pendingId.value = null;
  }
}
</script>

<template>
  <UiModal :open="open" title="Start Trading" size="sm" @close="emit('close')">
    <template #icon>
      <Wallet :size="17" class="text-purple" />
    </template>

    <!-- Order: wallets found in this browser, then Google / email, then (only if none found) wallets to install. -->
    <div v-if="installedWallets.length" class="wallet-section">
      <div class="section-label">Detected Wallets</div>
      <button
        v-for="w in installedWallets"
        :key="w.id"
        type="button"
        class="wallet-row"
        :disabled="connecting"
        @click="onSelectWallet(w)"
      >
        <div class="jn-row-inline">
          <img
            v-if="w.iconDataUrl && !brokenIcons.has(w.id)"
            :src="w.iconDataUrl"
            alt=""
            class="wallet-logo"
            @error="markBroken(w.id)"
          />
          <span v-else class="wallet-logo wallet-letter" aria-hidden="true">{{ w.name.charAt(0) }}</span>
          <span class="wallet-name">{{ w.name }}</span>
        </div>
        <Loader2 v-if="connecting && pendingId === w.id" :size="14" class="jn-spin text-purple" />
      </button>
    </div>

    <template v-if="magicOn">
      <div v-if="installedWallets.length" class="or"><span>or</span></div>
      <div class="social">
        <button type="button" class="social-btn" :disabled="connecting" @click="onMagic({ google: true })">
          <svg class="g-logo" viewBox="0 0 48 48" aria-hidden="true">
            <path fill="#FFC107" d="M43.6 20.5H42V20H24v8h11.3C33.7 32.7 29.2 36 24 36c-6.6 0-12-5.4-12-12s5.4-12 12-12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 12.9 4 4 12.9 4 24s8.9 20 20 20 20-8.9 20-20c0-1.3-.1-2.4-.4-3.5z" />
            <path fill="#FF3D00" d="M6.3 14.7l6.6 4.8C14.7 15.1 19 12 24 12c3.1 0 5.8 1.2 7.9 3.1l5.7-5.7C34 6.1 29.3 4 24 4 16.3 4 9.7 8.3 6.3 14.7z" />
            <path fill="#4CAF50" d="M24 44c5.2 0 9.9-2 13.4-5.2l-6.2-5.2C29.2 35.1 26.7 36 24 36c-5.2 0-9.6-3.3-11.3-8l-6.5 5C9.5 39.6 16.2 44 24 44z" />
            <path fill="#1976D2" d="M43.6 20.5H42V20H24v8h11.3c-.8 2.2-2.2 4.2-4.1 5.6l6.2 5.2C37 39.2 44 34 44 24c0-1.3-.1-2.4-.4-3.5z" />
          </svg>
          <span>Continue with Google</span>
          <Loader2 v-if="connecting && pendingId === 'magic-google'" :size="14" class="jn-spin text-purple" />
        </button>
        <form class="email-row" @submit.prevent="onMagic({ email: email.trim() })">
          <input v-model="email" type="email" required autocomplete="email" placeholder="you@email.com" aria-label="Email" class="email-in" :disabled="connecting" />
          <button type="submit" class="btn-primary email-go" :disabled="connecting || !email.trim()">
            <Loader2 v-if="connecting && pendingId === 'magic-email'" :size="14" class="jn-spin" />
            <span v-else>Continue</span>
          </button>
        </form>
      </div>
    </template>

    <div v-if="!installedWallets.length && moreWallets.length" class="wallet-section">
      <div v-if="magicOn" class="or"><span>Or Get a Wallet</span></div>
      <div v-else class="section-label">Get a Wallet</div>
      <a
        v-for="w in moreWallets"
        :key="w.id"
        :href="w.installUrl"
        target="_blank"
        rel="noopener noreferrer"
        class="wallet-row wallet-install-row"
      >
        <span class="jn-row-inline">
          <img
            v-if="w.iconDataUrl && !brokenIcons.has(w.id)"
            :src="w.iconDataUrl"
            alt=""
            class="wallet-logo"
            @error="markBroken(w.id)"
          />
          <span v-else class="wallet-logo wallet-letter" aria-hidden="true">{{ w.name.charAt(0) }}</span>
          <span class="wallet-name text-muted">{{ w.name }}</span>
        </span>
        <span class="jn-row-inline text-xs text-purple">
          Install <ArrowUpRight :size="12" />
        </span>
      </a>
    </div>

    <p v-if="walletError" class="text-short text-sm err-text">{{ walletError }}</p>

    <div class="or"><span>or try with $0</span></div>
    <button type="button" class="demo-btn" :disabled="connecting || demoStarting" @click="onStartJudgeDemo">
      <Play :size="14" />
      <span>Try Instant Demo ($0 · No Wallet)</span>
      <Loader2 v-if="demoStarting" :size="14" class="jn-spin text-purple" />
    </button>

    <p class="text-dim text-xs foot-note">
      115 Phoenix perps + World markets · Live mainnet exit guard · Instant privacy check. Your PIN + wallet approval keep keys strictly on this device.
    </p>
  </UiModal>
</template>

<style scoped>
.wallet-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.section-label {
  font-size: var(--jn-text-xs);
  font-weight: 600;
  color: var(--jn-text-subtle);
  text-transform: uppercase;
  letter-spacing: 0.05em;
}

.wallet-row {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 12px;
  border-radius: var(--jn-r-row);
  background-color: var(--jn-control-bg);
  border: 1px solid var(--jn-edge);
  transition: background-color var(--jn-dur) var(--jn-ease), border-color var(--jn-dur) var(--jn-ease);
}

.wallet-row:hover:not(:disabled) {
  background-color: var(--jn-control-bg-hover);
  border-color: var(--jn-edge-strong);
}

.wallet-logo {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  flex-shrink: 0;
  object-fit: contain;
}

.wallet-letter {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--jn-brand-tint);
  color: var(--jn-brand-text);
  font-weight: 700;
  font-size: 13px;
}

.wallet-name {
  font-size: var(--jn-text-body);
  font-weight: 500;
}

.empty-detected {
  padding: 12px;
}

.empty-detected p {
  margin: 0;
  font-size: var(--jn-text-sm);
}

.err-text,
.foot-note {
  margin: 0;
  line-height: 1.4;
}
.social {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.social-btn {
  width: 100%;
  height: 46px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  border: 0;
  border-radius: 12px;
  background: #fff;
  color: #111;
  font-weight: 600;
  font-size: 14px;
  cursor: pointer;
}
.social-btn:hover:not(:disabled) {
  background: #ececec;
}
.g-logo {
  width: 18px;
  height: 18px;
}
.email-row {
  display: flex;
  gap: 8px;
}
.email-in {
  flex: 1;
  min-width: 0;
  height: 46px;
  padding: 0 14px;
  border-radius: 12px;
  border: 1px solid var(--jn-edge);
  background: var(--jn-control-bg);
  color: var(--jn-text);
  font-size: 14px;
}
.email-in:focus {
  outline: none;
  border-color: var(--jn-brand);
}
.email-go {
  height: 46px;
  min-width: 104px;
  border-radius: 12px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.or {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 4px 0 2px;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.or::before,
.or::after {
  content: '';
  flex: 1;
  height: 1px;
  background: var(--jn-edge);
}
.demo-btn {
  width: 100%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 42px;
  border-radius: var(--jn-r-row);
  border: 1px solid rgb(139 92 246 / 0.42);
  background: rgb(124 58 237 / 0.14);
  color: #ddd6fe;
  font-size: var(--jn-text-sm);
  font-weight: 600;
  cursor: pointer;
  transition: background-color var(--jn-dur) var(--jn-ease), border-color var(--jn-dur) var(--jn-ease);
}
.demo-btn:hover:not(:disabled) {
  background: rgb(124 58 237 / 0.24);
  border-color: rgb(167 139 250 / 0.65);
}
</style>
