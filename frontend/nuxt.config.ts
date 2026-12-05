export default defineNuxtConfig({
  compatibilityDate: '2025-02-01',
  devtools: { enabled: false },
  telemetry: false,
  ssr: false,
  srcDir: 'app/',
  typescript: {
    strict: true,
    typeCheck: false,
  },
  vite: {
    optimizeDeps: {
      exclude: ['@lightprotocol/hasher.rs'],
    },
    worker: {
      format: 'es',
    },
  },
  runtimeConfig: {
    public: {
      apiBase: process.env.NUXT_PUBLIC_API_BASE || 'http://127.0.0.1:8080',
    },
  },
});
