export default defineNuxtConfig({
  compatibilityDate: '2025-02-01',
  devtools: { enabled: false },
  telemetry: false,
  ssr: false,
  srcDir: 'app/',
  dir: {
    public: '../public',
  },
  css: ['~/assets/css/theme.css'],
  app: {
    head: {
      title: 'Janus | Private Solana Perps & Predictions',
      meta: [
        { name: 'viewport', content: 'width=device-width, initial-scale=1' },
        { name: 'theme-color', content: '#000000' },
        {
          name: 'description',
          content: 'Wallet-unlinkable perpetuals and prediction markets terminal on Solana mainnet.',
        },
        { property: 'og:title', content: 'Janus | Private Solana Perps & Predictions' },
        {
          property: 'og:description',
          content: 'Wallet-unlinkable perpetuals and prediction markets terminal on Solana mainnet.',
        },
        { property: 'og:type', content: 'website' },
      ],
      link: [
        { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' },
        { rel: 'manifest', href: '/manifest.webmanifest' },
        { rel: 'preconnect', href: 'https://fonts.googleapis.com' },
        { rel: 'preconnect', href: 'https://fonts.gstatic.com', crossorigin: '' },
        {
          rel: 'stylesheet',
          href: 'https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600;700&family=JetBrains+Mono:wght@400;500;600&display=swap',
        },
        // Google Material Symbols, subset to the icons we use (keep names sorted; add new ones
        // here when MIcon gets a new name).
        {
          rel: 'stylesheet',
          href: 'https://fonts.googleapis.com/css2?family=Material+Symbols+Rounded:opsz,wght,FILL,GRAD@20..24,400..600,0..1,0&icon_names=account_balance_wallet,add,arrow_outward,attach_money,auto_awesome,bolt,candlestick_chart,check,check_circle,close,content_copy,encrypted,error,event,event_upcoming,expand_more,fingerprint,flag,gavel,help,home,hourglass_top,key,local_fire_department,lock,lock_open,logout,open_in_new,payments,percent,query_stats,refresh,schedule,search,search_off,sell,shield_lock,sports_soccer,star,storefront,swap_vert,timeline,toll,trending_down,trending_up,verified_user,visibility_off&display=swap',
        },
      ],
    },
  },
  spaLoadingTemplate: 'spa-loading-template.html',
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
  // Ship .gz and .br next to every built asset; Nitro serves the matching encoding
  // (same setup as the NullBot dashboard).
  nitro: {
    // pnpm doesn't hoist nitropack, so typecheck sees Nuxt's empty fallback Nitro type; the
    // option is real and the build honours it.
    // @ts-ignore
    compressPublicAssets: { gzip: true, brotli: true },
  },
  runtimeConfig: {
    public: {
      apiBase: process.env.NUXT_PUBLIC_API_BASE || 'http://127.0.0.1:8080',
      // Magic publishable key (pk_...). Safe in the browser; never put the secret key here.
      magicKey: process.env.NUXT_PUBLIC_MAGIC_KEY || process.env.MAGIC_API_KEY || '',
    },
  },
});
