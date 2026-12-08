<script setup lang="ts">
/**
 * Market chat. Anyone can read; posting needs an unlocked Shield, which signs each comment.
 * You appear under a stable pseudonym (e.g. "violet-otter-3f2a") that the server derives with
 * a secret, so nobody can match it to your Shield or wallet. New comments arrive live.
 */
import { ed25519 } from '@noble/curves/ed25519.js';
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import MIcon from '../ui/MIcon.vue';
import { useJanusApi } from '../../composables/useJanusApi';
import { joinChat, type ChatMessage } from '../../composables/useLiveStream';
import { log } from '../../composables/useLog';
import { agoLabel } from '../../composables/usePredictionMarkets';
import { useSessionKey } from '../../composables/useSessionKey';

const props = defineProps<{ venue: string; eventId: string }>();
const emit = defineEmits<{ (e: 'open-session'): void }>();

const api = useJanusApi();
const { activeSession } = useSessionKey();
const room = computed(() => `${props.venue}:${props.eventId}`);

const comments = ref<ChatMessage[]>([]);
const total = ref(0);
const loading = ref(true);
const loadErr = ref<string | null>(null);
const draft = ref('');
const posting = ref(false);
const postErr = ref<string | null>(null);
const myHandle = ref<string | null>(null);
const MAX = 500;

let leave: (() => void) | null = null;

async function load() {
  loading.value = true;
  loadErr.value = null;
  try {
    const r = await api.getComments(room.value);
    comments.value = r.comments;
    total.value = r.total;
  } catch (e) {
    log.warn('comments', e);
    loadErr.value = 'Comments did not load.';
  } finally {
    loading.value = false;
  }
}

function onLive(m: ChatMessage) {
  if (m.room !== room.value || comments.value.some((c) => c.id === m.id)) return;
  comments.value = [m, ...comments.value].slice(0, 200);
  total.value += 1;
}

watch(
  room,
  () => {
    leave?.();
    comments.value = [];
    void load();
    leave = joinChat(room.value, onLive);
  },
  { immediate: true },
);
onBeforeUnmount(() => leave?.());

const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');

async function post() {
  postErr.value = null;
  const body = draft.value.trim();
  if (!body || posting.value) return;
  if (!activeSession.value) {
    emit('open-session');
    return;
  }
  posting.value = true;
  try {
    const signedAt = Date.now();
    const bodyHash = hex(new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(body))));
    const msg = new TextEncoder().encode(`janus-comment:v1\n${room.value}\n${signedAt}\n${bodyHash}`);
    const sig = ed25519.sign(msg, activeSession.value.keypair.secretKey.slice(0, 32));
    const res = await api.postComment({
      room: room.value,
      body,
      author_pubkey: activeSession.value.pubkey,
      signed_at_ms: signedAt,
      signature: hex(sig),
    });
    myHandle.value = res.comment.handle;
    onLive(res.comment);
    draft.value = '';
  } catch (e) {
    log.warn('comment-post', e);
    postErr.value = e instanceof Error ? e.message : String(e);
  } finally {
    posting.value = false;
  }
}

function initials(h: string) {
  const [a, b] = h.split('-');
  return `${a?.[0] || ''}${b?.[0] || ''}`.toUpperCase();
}
function hue(h: string) {
  let x = 0;
  for (const c of h) x = (x * 31 + c.charCodeAt(0)) >>> 0;
  return x % 360;
}
</script>

<template>
  <section class="cm" aria-labelledby="cm-title">
    <header class="cm-head">
      <h2 id="cm-title">Comments <span v-if="total" class="count">{{ total }}</span></h2>
      <span class="anon"><MIcon name="visibility_off" :size="14" /> You post under a pseudonym</span>
    </header>

    <form class="composer" @submit.prevent="post">
      <textarea
        v-model="draft"
        :maxlength="MAX"
        rows="2"
        :placeholder="activeSession ? 'Share your take…' : 'Unlock your Shield to comment'"
        :disabled="posting"
        @focus="!activeSession && emit('open-session')"
        @keydown.meta.enter.prevent="post"
        @keydown.ctrl.enter.prevent="post"
      />
      <div class="c-foot">
        <span class="mono left">{{ MAX - draft.length }}</span>
        <span v-if="myHandle" class="me">Posting as <strong>{{ myHandle }}</strong></span>
        <button type="submit" class="btn-primary send" :disabled="posting || !draft.trim()">
          {{ posting ? 'Posting…' : 'Post' }}
        </button>
      </div>
      <p v-if="postErr" class="err">{{ postErr }}</p>
    </form>

    <p v-if="loading && !comments.length" class="muted">Loading comments…</p>
    <p v-else-if="loadErr" class="muted">{{ loadErr }} <button type="button" class="retry" @click="load">Retry</button></p>
    <p v-else-if="!comments.length" class="muted">No comments yet. Be the first.</p>
    <TransitionGroup v-else tag="ul" name="c-in" class="list">
      <li v-for="c in comments" :key="c.id" class="c">
        <span class="av" :style="{ background: `hsl(${hue(c.handle)} 55% 35%)` }">{{ initials(c.handle) }}</span>
        <div class="c-body">
          <div class="c-meta">
            <strong>{{ c.handle }}</strong>
            <span>{{ agoLabel(c.ts) || 'just now' }}</span>
          </div>
          <p>{{ c.body }}</p>
        </div>
      </li>
    </TransitionGroup>
  </section>
</template>

<style scoped>
.cm {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px;
  border-radius: 20px;
  background: var(--jn-surface);
}
.cm-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}
h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
}
.count {
  font-size: 13px;
  color: var(--jn-text-subtle);
  font-weight: 500;
  margin-left: 4px;
}
.anon {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  color: var(--jn-text-subtle);
}
.composer {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
textarea {
  resize: vertical;
  min-height: 64px;
  border-radius: 14px;
  border: 1px solid transparent;
  background: rgb(255 255 255 / 0.05);
  color: var(--jn-text);
  padding: 12px 14px;
  font: inherit;
  font-size: 14px;
}
textarea:focus {
  outline: none;
  border-color: rgb(139 92 246 / 0.55);
}
.c-foot {
  display: flex;
  align-items: center;
  gap: 10px;
}
.left {
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.me {
  font-size: 12px;
  color: var(--jn-text-muted);
}
.send {
  margin-left: auto;
  height: 34px;
  padding: 0 16px;
  border-radius: 10px;
}
.err {
  margin: 0;
  font-size: 12px;
  color: #f87171;
}
.muted {
  margin: 0;
  font-size: 13px;
  color: var(--jn-text-subtle);
}
.retry {
  border: 0;
  background: none;
  color: var(--jn-brand-text);
  font-weight: 600;
  cursor: pointer;
}
.list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.c {
  display: flex;
  gap: 10px;
}
.av {
  width: 32px;
  height: 32px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  font-size: 11px;
  font-weight: 700;
  color: #fff;
  flex-shrink: 0;
}
.c-body {
  min-width: 0;
}
.c-meta {
  display: flex;
  gap: 8px;
  align-items: baseline;
}
.c-meta strong {
  font-size: 13px;
}
.c-meta span {
  font-size: 11px;
  color: var(--jn-text-subtle);
}
.c-body p {
  margin: 3px 0 0;
  font-size: 14px;
  line-height: 1.5;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.c-in-enter-active {
  transition: opacity 260ms ease, transform 260ms ease, background-color 1.2s ease;
}
.c-in-enter-from {
  opacity: 0;
  transform: translateY(-6px);
}
</style>
