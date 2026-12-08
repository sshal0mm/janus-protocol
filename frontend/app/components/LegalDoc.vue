<script setup lang="ts">
/** Shared layout for the legal pages: title, effective date, a contents list and the body. */
defineProps<{ title: string; updated: string; sections: { id: string; label: string }[] }>();
</script>

<template>
  <article class="legal">
    <header class="legal-head">
      <h1>{{ title }}</h1>
      <p class="legal-date">Last updated {{ updated }}</p>
    </header>
    <div class="legal-grid">
      <nav class="legal-toc" aria-label="Contents">
        <a v-for="s in sections" :key="s.id" :href="`#${s.id}`">{{ s.label }}</a>
      </nav>
      <div class="legal-body">
        <slot />
      </div>
    </div>
  </article>
</template>

<style scoped>
.legal {
  max-width: 1040px;
  margin: 12px auto 24px;
}
.legal-head {
  padding-bottom: 20px;
  border-bottom: 1px solid var(--jn-divider);
}
h1 {
  margin: 0;
  font-size: 32px;
  font-weight: 800;
  letter-spacing: -0.02em;
}
.legal-date {
  margin: 6px 0 0;
  color: var(--jn-text-subtle);
  font-size: var(--jn-text-sm);
}
.legal-grid {
  display: grid;
  grid-template-columns: 220px minmax(0, 1fr);
  gap: 40px;
  padding-top: 24px;
}
.legal-toc {
  position: sticky;
  top: 88px;
  align-self: start;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.legal-toc a {
  padding: 6px 10px;
  border-radius: 8px;
  color: var(--jn-text-muted);
  font-size: var(--jn-text-sm);
  text-decoration: none;
}
.legal-toc a:hover {
  background: var(--jn-control-bg);
  color: var(--jn-text);
}
.legal-body {
  max-width: 720px;
}
.legal-body :deep(section) {
  scroll-margin-top: 88px;
  padding-bottom: 8px;
}
.legal-body :deep(h2) {
  margin: 28px 0 10px;
  font-size: 19px;
  font-weight: 700;
}
.legal-body :deep(section:first-child h2) {
  margin-top: 0;
}
.legal-body :deep(h3) {
  margin: 18px 0 6px;
  font-size: var(--jn-text-body);
  font-weight: 700;
}
.legal-body :deep(p),
.legal-body :deep(li) {
  color: var(--jn-text-muted);
  line-height: 1.7;
  font-size: var(--jn-text-body);
}
.legal-body :deep(p) {
  margin: 0 0 12px;
}
.legal-body :deep(ul) {
  margin: 0 0 12px;
  padding-left: 20px;
}
.legal-body :deep(li) {
  margin-bottom: 6px;
}
.legal-body :deep(strong) {
  color: var(--jn-text);
}
.legal-body :deep(a) {
  color: var(--jn-brand-text);
}
.legal-body :deep(.callout) {
  padding: 14px 16px;
  border-radius: 14px;
  background: var(--jn-brand-tint);
  border: 1px solid var(--jn-brand-tint-edge);
  color: var(--jn-text);
  margin: 0 0 16px;
}
.legal-body :deep(table) {
  width: 100%;
  border-collapse: collapse;
  margin: 0 0 14px;
  font-size: var(--jn-text-sm);
}
.legal-body :deep(th),
.legal-body :deep(td) {
  text-align: left;
  padding: 9px 10px;
  border-bottom: 1px solid var(--jn-divider);
  color: var(--jn-text-muted);
  vertical-align: top;
}
.legal-body :deep(th) {
  color: var(--jn-text);
  font-weight: 600;
}
@media (max-width: 860px) {
  .legal-grid {
    grid-template-columns: 1fr;
    gap: 16px;
  }
  .legal-toc {
    position: static;
    flex-direction: row;
    flex-wrap: wrap;
  }
}
</style>
