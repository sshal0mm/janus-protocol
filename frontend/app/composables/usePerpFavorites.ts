import { ref } from 'vue';

/** Starred perps markets, kept in this browser only (never sent anywhere). */
const KEY = 'janus.perps.favorites';
const favorites = ref<string[]>([]);
let loaded = false;

function load() {
  if (loaded || typeof window === 'undefined') return;
  loaded = true;
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) || '[]');
    if (Array.isArray(raw)) favorites.value = raw.filter((s) => typeof s === 'string').map((s) => s.toUpperCase());
  } catch {
    favorites.value = [];
  }
}

export function usePerpFavorites() {
  load();
  const isFavorite = (symbol: string) => favorites.value.includes(symbol.toUpperCase());
  function toggleFavorite(symbol: string) {
    const s = symbol.toUpperCase();
    favorites.value = isFavorite(s) ? favorites.value.filter((x) => x !== s) : [...favorites.value, s];
    try {
      localStorage.setItem(KEY, JSON.stringify(favorites.value));
    } catch {
      // Storage full or blocked: the star still works for this visit.
    }
  }
  return { favorites, isFavorite, toggleFavorite };
}
