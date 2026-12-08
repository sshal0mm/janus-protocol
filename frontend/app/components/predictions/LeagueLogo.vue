<script setup lang="ts">
/**
 * League/event logo that fills its box. A dark logo on a see-through background would vanish
 * on Janus's black, so only those get a white tile. Everything else (photos, filled or
 * coloured logos) shows as-is, edge to edge.
 *
 * The check reads the logo's pixels once (through our API, since the image hosts send no CORS
 * headers) and is remembered per image in this browser.
 */
import { onMounted, ref, watch } from 'vue';
import { getApiBase } from '../../composables/useJanusApi';

const props = withDefaults(defineProps<{ src: string; size?: number; radius?: number }>(), { size: 40, radius: 12 });

type Tone = { tile: boolean; clear: boolean };
const STORE = 'janus.logotone.v1';
const memo: Map<string, Tone> = ((globalThis as any).__janusLogoTone ??= new Map());
if (!memo.size && typeof localStorage !== 'undefined') {
  try {
    for (const [k, v] of Object.entries(JSON.parse(localStorage.getItem(STORE) || '{}'))) memo.set(k, v as Tone);
  } catch {
    /* ignore */
  }
}
function remember(src: string, t: Tone) {
  memo.set(src, t);
  try {
    const all = Object.fromEntries([...memo.entries()].slice(-500));
    localStorage.setItem(STORE, JSON.stringify(all));
  } catch {
    /* storage full or blocked: memory only */
  }
}

const base = getApiBase();
const tone = ref<Tone | null>(memo.get(props.src) ?? null);

function inspect(src: string) {
  if (memo.has(src)) return void (tone.value = memo.get(src)!);
  tone.value = null;
  const img = new Image();
  img.crossOrigin = 'anonymous';
  img.onload = () => {
    try {
      const n = 32;
      const c = document.createElement('canvas');
      c.width = c.height = n;
      const ctx = c.getContext('2d', { willReadFrequently: true })!;
      ctx.drawImage(img, 0, 0, n, n);
      const d = ctx.getImageData(0, 0, n, n).data;
      let clearPx = 0;
      let solid = 0;
      let lum = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i + 3]! < 40) {
          clearPx++;
          continue;
        }
        solid++;
        lum += (0.2126 * d[i]! + 0.7152 * d[i + 1]! + 0.0722 * d[i + 2]!) / 255;
      }
      const clear = clearPx / (n * n) > 0.08;
      // See-through and mostly dark ink: it would disappear on black, so give it a white tile.
      const t = { clear, tile: clear && solid > 0 && lum / solid < 0.42 };
      remember(src, t);
      if (src === props.src) tone.value = t;
    } catch {
      /* unreadable: show as-is */
    }
  };
  img.src = `${base}/api/logo?u=${encodeURIComponent(src)}`;
}

onMounted(() => inspect(props.src));
watch(
  () => props.src,
  (s) => inspect(s),
);
</script>

<template>
  <span
    class="lg"
    :class="{ tile: tone?.tile }"
    :style="{ width: `${size}px`, height: `${size}px`, borderRadius: `${radius}px`, padding: tone?.tile ? `${Math.round(size * 0.1)}px` : 0 }"
  >
    <img :src="src" alt="" loading="lazy" decoding="async" :style="{ objectFit: tone?.clear ? 'contain' : 'cover' }" />
  </span>
</template>

<style scoped>
.lg {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  overflow: hidden;
  box-sizing: border-box;
}
.lg.tile {
  background: #fff;
}
.lg img {
  width: 100%;
  height: 100%;
  display: block;
}
</style>
