/**
 * App-wide error capture and the price "impact frame" directive.
 */
import { log } from '../composables/useLog';

export default defineNuxtPlugin((nuxtApp) => {
  // The icon font loads with display=swap so text never waits for it. Until it arrives, icons stay
  // invisible (their box is already sized), so ligature names like "expand_more" never flash.
  const iconsReady = () => document.documentElement.classList.add('icons-ready');
  if (document.fonts?.load) {
    void document.fonts.load('20px "Material Symbols Rounded"').then(iconsReady, iconsReady);
    window.setTimeout(iconsReady, 3000);
  } else iconsReady();

  // Anything thrown inside components, and anything nobody awaited, ends up in one log.
  nuxtApp.vueApp.config.errorHandler = (err, _instance, info) => log.error('vue', err, { info });
  window.addEventListener('unhandledrejection', (ev) => log.error('unhandled', ev.reason));
  window.addEventListener('error', (ev) => {
    // Resource load failures (images) are handled by their components' fallbacks.
    if (ev.error) log.error('window', ev.error, { source: ev.filename, line: ev.lineno });
  });

  /**
   * v-tick="number": flash green when the bound value rises, red when it falls. A short impact
   * frame makes live price moves visible without stealing attention. First render and
   * unchanged values do nothing; reduced-motion users get a static color change only.
   */
  nuxtApp.vueApp.directive<HTMLElement, number | null | undefined>('tick', {
    updated(el, binding) {
      const next = binding.value;
      const prev = binding.oldValue;
      if (typeof next !== 'number' || typeof prev !== 'number' || next === prev) return;
      const cls = next > prev ? 'tick-up' : 'tick-down';
      el.classList.remove('tick-up', 'tick-down');
      // Restart the animation even on consecutive moves in the same direction.
      void el.offsetWidth;
      el.classList.add(cls);
      window.setTimeout(() => el.classList.remove(cls), 900);
    },
  });
});
