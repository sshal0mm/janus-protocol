/**
 * Clean URLs: Janus never puts `?` or `=` in the address bar.
 *
 *   /predictions/jup-poly-89559                       Jupiter event POLY-89559
 *   /predictions/world-event/WXEPL-26DEC051230LIVECHEL World event (ticker as-is)
 *
 * What used to ride in the query string (which outcome/side to preselect, which perp to open)
 * is handed over in memory as a one-shot "intent" that the destination page consumes.
 */
import { ref } from 'vue';

export type Venue = 'jupiter_prediction' | 'world';

export function eventPath(ev: { venue?: string | null; event_id: string }): string {
  if (ev.venue === 'world') return `/predictions/world-event/${encodeURIComponent(ev.event_id)}`;
  return `/predictions/jup-${encodeURIComponent(ev.event_id.toLowerCase())}`;
}

/** Inverse of eventPath. Returns null for paths that are not an event. */
export function parseEventPath(parts: string[]): { venue: Venue; eventId: string } | null {
  const [a, b] = parts.map((p) => decodeURIComponent(p));
  if (a === 'world-event' && b) return { venue: 'world', eventId: b };
  if (a && !b && a.startsWith('jup-')) return { venue: 'jupiter_prediction', eventId: a.slice(4).toUpperCase() };
  return null;
}

interface EventIntent {
  eventId: string;
  marketId?: string;
  side?: 'yes' | 'no';
}
let eventIntent: EventIntent | null = null;
export function setEventIntent(i: EventIntent) {
  eventIntent = i;
}
/** One-shot: returns the intent for this event (if any) and clears it. */
export function takeEventIntent(eventId: string): EventIntent | null {
  const i = eventIntent;
  eventIntent = null;
  return i && i.eventId === eventId ? i : null;
}

/** Perps market to open on the next visit to the trade page (from search). */
export const perpIntent = ref<string | null>(null);
