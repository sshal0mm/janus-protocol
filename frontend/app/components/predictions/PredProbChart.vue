<script setup lang="ts">
/**
 * Janus probability chart: a from-scratch SVG line chart (no charting library).
 * Multi-series % lines, adaptive axes, hover/touch crosshair with a tooltip,
 * non-overlapping last-value labels and a live pulse on the latest point.
 */
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import OutcomeName from './OutcomeName.vue';

export interface ProbSeries {
  id: string;
  label: string;
  color: string;
  points: [number, number][];
}

const props = withDefaults(
  defineProps<{ series: ProbSeries[]; loading?: boolean; height?: number; showLegend?: boolean }>(),
  { loading: false, height: 280, showLegend: true },
);

const range = ref<'6h' | '1d' | '1w'>('1w');
const RANGE_SECS = { '6h': 6 * 3600, '1d': 86400, '1w': 7 * 86400 } as const;

// ---- Layout ----
const wrapRef = ref<HTMLDivElement | null>(null);
const width = ref(600);
let ro: ResizeObserver | null = null;
onMounted(() => {
  if (!wrapRef.value) return;
  width.value = wrapRef.value.clientWidth || 600;
  if (typeof ResizeObserver !== 'undefined') {
    ro = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w && Math.abs(w - width.value) > 0.5) width.value = w;
    });
    ro.observe(wrapRef.value);
  }
});
onBeforeUnmount(() => ro?.disconnect());

const PAD = { top: 12, right: 58, bottom: 24, left: 4 };
const plotW = computed(() => Math.max(40, width.value - PAD.left - PAD.right));
const plotH = computed(() => Math.max(40, props.height - PAD.top - PAD.bottom));

// ---- Data in the visible window (strictly ascending, de-duplicated) ----
function windowed(points: [number, number][]): [number, number][] {
  if (!points.length) return points;
  const end = points[points.length - 1]![0];
  const start = end - RANGE_SECS[range.value];
  const out: [number, number][] = [];
  let lastT = -Infinity;
  for (const p of points) {
    if (p[0] < start || p[0] <= lastT || !Number.isFinite(p[1])) continue;
    out.push(p);
    lastT = p[0];
  }
  return out;
}
const visible = computed(() => props.series.map((s) => ({ ...s, pts: windowed(s.points) })));
const hasData = computed(() => visible.value.some((s) => s.pts.length > 1));

const tDomain = computed<[number, number]>(() => {
  let lo = Infinity;
  let hi = -Infinity;
  for (const s of visible.value) {
    if (!s.pts.length) continue;
    lo = Math.min(lo, s.pts[0]![0]);
    hi = Math.max(hi, s.pts[s.pts.length - 1]![0]);
  }
  if (!Number.isFinite(lo)) return [0, 1];
  return lo === hi ? [lo - 60, hi + 60] : [lo, hi];
});

/** Y domain: data extent padded, snapped to a "nice" step, clamped to 0–100. */
const yScale = computed(() => {
  let lo = Infinity;
  let hi = -Infinity;
  for (const s of visible.value) for (const [, v] of s.pts) ((lo = Math.min(lo, v)), (hi = Math.max(hi, v)));
  if (!Number.isFinite(lo)) ((lo = 0), (hi = 100));
  const span = Math.max(hi - lo, 4);
  const pad = span * 0.12;
  const rough = (span + pad * 2) / 4;
  const step = [1, 2, 2.5, 5, 10, 20, 25, 50].find((x) => x >= rough) ?? 25;
  const min = Math.max(0, Math.floor((lo - pad) / step) * step);
  const max = Math.min(100, Math.ceil((hi + pad) / step) * step);
  const ticks: number[] = [];
  for (let v = min; v <= max + 1e-9; v += step) ticks.push(Number(v.toFixed(2)));
  return { min, max: max === min ? min + step : max, ticks };
});

const x = (t: number) => PAD.left + ((t - tDomain.value[0]) / (tDomain.value[1] - tDomain.value[0])) * plotW.value;
const y = (v: number) => PAD.top + (1 - (v - yScale.value.min) / (yScale.value.max - yScale.value.min)) * plotH.value;

const paths = computed(() =>
  visible.value.map((s) => {
    if (s.pts.length < 2) return { ...s, d: '', area: '' };
    let d = '';
    for (let i = 0; i < s.pts.length; i++) {
      const [t, v] = s.pts[i]!;
      d += `${i ? 'L' : 'M'}${x(t).toFixed(1)},${y(v).toFixed(1)}`;
    }
    const base = (PAD.top + plotH.value).toFixed(1);
    const area = `${d}L${x(s.pts[s.pts.length - 1]![0]).toFixed(1)},${base}L${x(s.pts[0]![0]).toFixed(1)},${base}Z`;
    return { ...s, d, area };
  }),
);
const single = computed(() => visible.value.length === 1);

/** Time axis ticks at round boundaries that fit the width. */
const xTicks = computed(() => {
  const [t0, t1] = tDomain.value;
  const span = t1 - t0;
  const maxTicks = Math.max(2, Math.floor(plotW.value / 90));
  const steps = [900, 1800, 3600, 7200, 14400, 21600, 43200, 86400, 172800, 604800];
  const step = steps.find((st) => span / st <= maxTicks) ?? 604800;
  const out: { t: number; label: string }[] = [];
  const offset = new Date().getTimezoneOffset() * 60;
  let t = Math.ceil((t0 - offset) / step) * step + offset;
  for (; t <= t1; t += step) {
    const d = new Date(t * 1000);
    const label =
      step >= 86400
        ? d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' })
        : d.getHours() === 0 && d.getMinutes() === 0
          ? d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' })
          : d.toLocaleTimeString('en-US', { hour: 'numeric', minute: d.getMinutes() ? '2-digit' : undefined });
    out.push({ t, label });
  }
  return out;
});

/** Last-value labels on the right edge, nudged apart so they never overlap. */
const endLabels = computed(() => {
  const H = 18;
  const items = paths.value
    .filter((s) => s.pts.length)
    .map((s) => {
      const v = s.pts[s.pts.length - 1]![1];
      return { id: s.id, color: s.color, v, cy: y(v), ly: y(v) };
    })
    .sort((a, b) => a.cy - b.cy);
  for (let i = 1; i < items.length; i++) items[i]!.ly = Math.max(items[i]!.ly, items[i - 1]!.ly + H);
  const maxY = PAD.top + plotH.value;
  for (let i = items.length - 1; i >= 0; i--) {
    const cap = i === items.length - 1 ? maxY : items[i + 1]!.ly - H;
    items[i]!.ly = Math.max(PAD.top, Math.min(items[i]!.ly, cap));
  }
  return items;
});

// ---- Legend: latest value and change over the window ----
const legend = computed(() =>
  visible.value.map((s) => {
    const last = s.pts.at(-1)?.[1] ?? null;
    const first = s.pts[0]?.[1] ?? null;
    return { ...s, last, delta: last !== null && first !== null ? Math.round(last - first) : null };
  }),
);

// ---- Hover / touch crosshair ----
const hoverT = ref<number | null>(null);
function nearest(pts: [number, number][], t: number): [number, number] | null {
  if (!pts.length) return null;
  let lo = 0;
  let hi = pts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (pts[mid]![0] < t) lo = mid + 1;
    else hi = mid;
  }
  const a = pts[Math.max(0, lo - 1)]!;
  const b = pts[lo]!;
  return Math.abs(a[0] - t) <= Math.abs(b[0] - t) ? a : b;
}
function onPointer(ev: PointerEvent) {
  const svg = ev.currentTarget as SVGElement;
  const rect = svg.getBoundingClientRect();
  const px = Math.min(Math.max(ev.clientX - rect.left, PAD.left), PAD.left + plotW.value);
  const [t0, t1] = tDomain.value;
  hoverT.value = t0 + ((px - PAD.left) / plotW.value) * (t1 - t0);
}
const hover = computed(() => {
  if (hoverT.value === null || !hasData.value) return null;
  const rows = visible.value
    .map((s) => ({ id: s.id, label: s.label, color: s.color, p: nearest(s.pts, hoverT.value!) }))
    .filter((r): r is typeof r & { p: [number, number] } => Boolean(r.p));
  if (!rows.length) return null;
  const t = rows[0]!.p[0];
  const hx = x(t);
  return {
    x: hx,
    time: new Date(t * 1000).toLocaleString('en-US', { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' }),
    rows: rows.sort((a, b) => b.p[1] - a.p[1]),
    flip: hx > PAD.left + plotW.value * 0.62,
  };
});

// Draw-in once per data identity (skipped for reduced motion via CSS).
const drawKey = ref(0);
watch(
  () => props.series.map((s) => s.id).join('|') + range.value,
  () => drawKey.value++,
);

const fmtPct = (v: number) => `${v < 1 ? v.toFixed(1) : Math.round(v)}%`;
</script>

<template>
  <div class="prob-chart">
    <div v-if="showLegend && series.length" class="legend">
      <span v-for="s in legend" :key="s.id" class="legend-item">
        <i class="dot" :style="{ background: s.color }" />
        <span class="legend-label"><OutcomeName :text="s.label" /></span>
        <strong class="mono">{{ s.last !== null ? fmtPct(s.last) : '—' }}</strong>
        <span v-if="s.delta" class="mono legend-delta" :class="s.delta > 0 ? 'text-yes' : 'text-no'">
          {{ s.delta > 0 ? '▲' : '▼' }}{{ Math.abs(s.delta) }}
        </span>
      </span>
    </div>

    <div ref="wrapRef" class="plot" :style="{ height: `${height}px` }">
      <svg
        v-if="hasData"
        :key="drawKey"
        class="plot-svg"
        :width="width"
        :height="height"
        :viewBox="`0 0 ${width} ${height}`"
        role="img"
        :aria-label="`Probability over time: ${legend.map((l) => `${l.label} ${l.last !== null ? fmtPct(l.last) : 'no data'}`).join(', ')}`"
        @pointermove="onPointer"
        @pointerdown="onPointer"
        @pointerleave="hoverT = null"
      >
        <defs>
          <linearGradient v-for="p in paths" :id="`pc-fill-${p.id}`" :key="p.id" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" :stop-color="p.color" stop-opacity="0.22" />
            <stop offset="100%" :stop-color="p.color" stop-opacity="0" />
          </linearGradient>
        </defs>

        <!-- Grid + y labels -->
        <g class="grid">
          <g v-for="v in yScale.ticks" :key="v">
            <line :x1="PAD.left" :x2="PAD.left + plotW" :y1="y(v)" :y2="y(v)" />
            <text :x="width - 6" :y="y(v) + 4" text-anchor="end">{{ v }}%</text>
          </g>
        </g>
        <g class="xaxis">
          <text v-for="tk in xTicks" :key="tk.t" :x="x(tk.t)" :y="height - 6" text-anchor="middle">{{ tk.label }}</text>
        </g>

        <!-- Series -->
        <path v-if="single && paths[0]?.area" :d="paths[0].area" :fill="`url(#pc-fill-${paths[0].id})`" class="area" />
        <path
          v-for="p in paths"
          :key="p.id"
          :d="p.d"
          :stroke="p.color"
          class="line"
          pathLength="1"
        />

        <!-- Live pulse on the latest point of each series -->
        <g v-for="l in endLabels" :key="`end-${l.id}`">
          <circle :cx="x(tDomain[1])" :cy="l.cy" r="7" :fill="l.color" class="pulse" />
          <circle :cx="x(tDomain[1])" :cy="l.cy" r="3" :fill="l.color" />
        </g>
        <!-- Last-value labels -->
        <g v-for="l in endLabels" :key="`lbl-${l.id}`" class="end-label">
          <rect :x="PAD.left + plotW + 6" :y="l.ly - 9" width="46" height="18" rx="4" :fill="l.color" />
          <text :x="PAD.left + plotW + 29" :y="l.ly + 4" text-anchor="middle">{{ fmtPct(l.v) }}</text>
        </g>

        <!-- Crosshair -->
        <g v-if="hover" class="crosshair">
          <line :x1="hover.x" :x2="hover.x" :y1="PAD.top" :y2="PAD.top + plotH" />
          <circle v-for="r in hover.rows" :key="r.id" :cx="hover.x" :cy="y(r.p[1])" r="4" :fill="r.color" stroke="#0a0a0a" stroke-width="2" />
        </g>
      </svg>

      <div
        v-if="hover"
        class="tip"
        :style="{ left: `${hover.x}px`, transform: hover.flip ? 'translateX(calc(-100% - 12px))' : 'translateX(12px)' }"
      >
        <div class="tip-time mono">{{ hover.time }}</div>
        <div v-for="r in hover.rows" :key="r.id" class="tip-row">
          <i class="dot" :style="{ background: r.color }" />
          <span class="tip-label"><OutcomeName :text="r.label" /></span>
          <strong class="mono">{{ fmtPct(r.p[1]) }}</strong>
        </div>
      </div>

      <div v-if="loading && !hasData" class="plot-state jn-skeleton" />
      <div v-else-if="!hasData" class="plot-state empty text-xs text-dim">No price history for this market yet</div>
    </div>

    <div class="range-row">
      <slot name="footer-left" />
      <div class="range-btns" role="group" aria-label="Chart range">
        <button
          v-for="r in (['6h', '1d', '1w'] as const)"
          :key="r"
          type="button"
          :class="{ active: range === r }"
          :aria-pressed="range === r"
          @click="range = r"
        >
          {{ r.toUpperCase() }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.prob-chart {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.legend {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 16px;
  font-size: var(--jn-text-xs);
}
.legend-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.legend-label {
  color: var(--jn-text-muted);
  max-width: 180px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.legend-delta {
  font-size: 11px;
}
.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
  display: inline-block;
}
.plot {
  position: relative;
  touch-action: pan-y;
}
.plot-svg {
  display: block;
  overflow: visible;
  cursor: crosshair;
  user-select: none;
}
.grid line {
  stroke: rgb(255 255 255 / 0.06);
  stroke-dasharray: 2 4;
}
.grid text,
.xaxis text {
  fill: #71717a;
  font: 500 11px var(--jn-font-mono, ui-monospace, monospace);
}
.line {
  fill: none;
  stroke-width: 2;
  stroke-linejoin: round;
  stroke-linecap: round;
  stroke-dasharray: 1;
  stroke-dashoffset: 1;
  animation: draw 700ms var(--jn-ease, ease-out) forwards;
}
.area {
  opacity: 0;
  animation: fade 500ms 300ms ease-out forwards;
}
.pulse {
  opacity: 0.35;
  transform-box: fill-box;
  transform-origin: center;
  animation: pulse 1.8s ease-out infinite;
}
.end-label text {
  fill: #0a0a0a;
  font: 700 11px var(--jn-font-mono, ui-monospace, monospace);
}
.crosshair line {
  stroke: rgb(167 139 250 / 0.55);
  stroke-dasharray: 3 3;
}
.tip {
  position: absolute;
  top: 8px;
  pointer-events: none;
  min-width: 150px;
  padding: 8px 10px;
  border-radius: var(--jn-r-row, 10px);
  background: rgb(15 15 18 / 0.96);
  border: 1px solid var(--jn-brand-tint-edge);
  box-shadow: 0 8px 24px rgb(0 0 0 / 0.45);
  font-size: var(--jn-text-xs);
  display: flex;
  flex-direction: column;
  gap: 4px;
  z-index: 2;
}
.tip-time {
  color: var(--jn-text-subtle);
  margin-bottom: 2px;
}
.tip-row {
  display: grid;
  grid-template-columns: 8px minmax(0, 1fr) auto;
  align-items: center;
  gap: 8px;
}
.tip-label {
  color: var(--jn-text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 160px;
}
.plot-state {
  position: absolute;
  inset: 0;
  border-radius: var(--jn-r-row);
}
.plot-state.empty {
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px dashed var(--jn-edge);
}
.range-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.range-btns {
  display: inline-flex;
  gap: 2px;
  margin-left: auto;
}
.range-btns > button {
  border: 0;
  background: transparent;
  color: var(--jn-text-subtle);
  font-size: var(--jn-text-xs);
  font-weight: 600;
  padding: 4px 8px;
  border-radius: var(--jn-r-xs);
}
.range-btns > button:hover:not(.active) {
  color: var(--jn-text);
  background: var(--jn-hover-faint);
}
.range-btns > button.active {
  color: var(--jn-brand-text);
  background: var(--jn-brand-tint);
}
@keyframes draw {
  to {
    stroke-dashoffset: 0;
  }
}
@keyframes fade {
  to {
    opacity: 1;
  }
}
@keyframes pulse {
  0% {
    transform: scale(0.6);
    opacity: 0.5;
  }
  100% {
    transform: scale(1.8);
    opacity: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .line {
    animation: none;
    stroke-dashoffset: 0;
  }
  .area {
    animation: none;
    opacity: 1;
  }
  .pulse {
    animation: none;
    opacity: 0;
  }
}
</style>
