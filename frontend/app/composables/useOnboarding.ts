import { ref } from 'vue';

/**
 * First-run onboarding: a one-time Welcome modal per wallet, then straight into the account
 * drawer with the PIN field focused. Shared state so the nav, the drawer and app.vue agree.
 */
const KEY = 'janus.welcome.seen';
/** Wallets that have opened a Shield on this device (hashed), so returning wallets see "Unlock". */
const SHIELD_KEY = 'janus.shield.known';
export const drawerOpen = ref(false);
/** Bumped to ask the drawer to focus its PIN field the next time it is open. */
export const focusPinTick = ref(0);
export const welcomeOpen = ref(false);
export const feesModalOpen = ref(false);
export const openGasOnSession = ref(false);
export type SessionModalTab = 'unlock' | 'fund' | 'withdraw';
export const sessionModalTab = ref<SessionModalTab>('unlock');

/** Stored as a short hash, so the list of wallets on this device is not kept in clear. */
function tag(wallet: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < wallet.length; i++) h = Math.imul(h ^ wallet.charCodeAt(i), 0x01000193) >>> 0;
  return h.toString(36);
}
function seenList(key = KEY): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(key) || '[]');
    return Array.isArray(v) ? v.filter((x) => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

export function useOnboarding() {
  const hasSeenWelcome = (wallet: string) => typeof window !== 'undefined' && seenList().includes(tag(wallet));
  function markWelcomeSeen(wallet: string) {
    try {
      const list = seenList();
      if (!list.includes(tag(wallet))) localStorage.setItem(KEY, JSON.stringify([...list, tag(wallet)].slice(-20)));
    } catch {
      // Storage blocked: the modal may show again next time, which is harmless.
    }
  }
  const hasShield = (wallet: string) => typeof window !== 'undefined' && seenList(SHIELD_KEY).includes(tag(wallet));
  function markShield(wallet: string) {
    try {
      const list = seenList(SHIELD_KEY);
      if (!list.includes(tag(wallet))) localStorage.setItem(SHIELD_KEY, JSON.stringify([...list, tag(wallet)].slice(-20)));
    } catch {
      // Storage blocked: this wallet just sees "Create" again next time.
    }
  }
  function openDrawer(opts: { focusPin?: boolean } = {}) {
    drawerOpen.value = true;
    if (opts.focusPin) focusPinTick.value++;
  }
  return { drawerOpen, welcomeOpen, feesModalOpen, openGasOnSession, focusPinTick, sessionModalTab, hasSeenWelcome, markWelcomeSeen, hasShield, markShield, openDrawer };
}
