import { defineConfig } from 'vitepress';
import fs from 'node:fs';
import path from 'node:path';

const grammarPath = path.resolve(__dirname, '../../editors/textmate/helonium.tmLanguage.json');
const heloniumGrammar = JSON.parse(fs.readFileSync(grammarPath, 'utf-8'));

export default defineConfig({
  base: '/wiki/',
  outDir: '../site/wiki',
  appearance: 'dark',
  title: 'Helonium Wiki',
  description: 'Sovereign Capability-Safe & AI-Native Systems Language (v2.0.0)',
  head: [
    ['link', { rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }],
    ['link', { rel: 'icon', type: 'image/png', sizes: '32x32', href: '/favicon-32x32.png' }],
    ['link', { rel: 'icon', type: 'image/x-icon', href: '/favicon.ico' }],
    ['link', { rel: 'apple-touch-icon', sizes: '180x180', href: '/apple-touch-icon.png' }],
    ['link', { rel: 'manifest', href: '/site.webmanifest' }],
    ['meta', { name: 'theme-color', content: '#06B6D4' }],
    ['meta', { property: 'og:image', content: '/og-image.png' }],
  ],
  ignoreDeadLinks: true,
  themeConfig: {
    logo: '/helonium-icon.svg',
    nav: [
      { text: 'Home', link: '/../', target: '_self' },
      { text: 'v2.0.0', link: '/why-helonium' },
      { text: 'Download', link: '/guide/download' },
      { text: 'Origin & Foundations', link: '/why-helonium' },
      { text: 'Real-World Use Cases', link: '/use-cases/authenticated-api-service' },
      { text: 'Standard Library', link: '/stdlib/data-and-regex' },
      { text: 'Tooling & Backends', link: '/tooling/cli-and-packaging' },
    ],
    sidebar: [
      {
        text: 'Origin & Foundations',
        collapsed: false,
        items: [
          { text: 'Why Helonium?', link: '/why-helonium' },
          { text: 'Download & Install', link: '/guide/download' },
          { text: 'Getting Started', link: '/guide/getting-started' },
          { text: 'Language Syntax', link: '/guide/language-syntax' },
          { text: 'Capabilities & Architecture', link: '/guide/capabilities-and-architecture' },
          { text: 'Oracles Reference', link: '/guide/oracles-reference' },
          { text: 'AI / DNA & RLVR', link: '/guide/ai-dna-and-rlvr' },
          { text: 'Security, Ed25519 & Sandboxing', link: '/guide/security-and-sandboxing' },
        ],
      },
      {
        text: 'Real-World Use Cases',
        collapsed: false,
        items: [
          { text: 'Authenticated API Service', link: '/use-cases/authenticated-api-service' },
          { text: 'Clean Architecture & Testing', link: '/use-cases/clean-architecture-and-testing' },
          { text: 'Realtime WebSocket & Wasm UI', link: '/use-cases/realtime-websocket-and-wasm-ui' },
          { text: 'Guarded AI, SIMD & C FFI', link: '/use-cases/gpu-deming-ai-and-c-ffi' },
        ],
      },
      {
        text: 'Standard Library',
        collapsed: false,
        items: [
          { text: 'Data & Regex', link: '/stdlib/data-and-regex' },
          { text: 'Crypto & Auth', link: '/stdlib/crypto-and-auth' },
          { text: 'HTTP & WebSocket', link: '/stdlib/http-and-websocket' },
          { text: 'Databases (PG & Redis)', link: '/stdlib/database-pg-redis' },
          { text: 'Time, UUID & Telemetry', link: '/stdlib/time-uuid-telemetry' },
          { text: 'Accelerator Packages (Math/ML/AI)', link: '/stdlib/accelerator-packages' },
        ],
      },
      {
        text: 'Tooling & Backends',
        collapsed: false,
        items: [
          { text: 'CLI & Packaging', link: '/tooling/cli-and-packaging' },
          { text: 'SDK & Bindgen', link: '/tooling/sdk-and-bindgen' },
          { text: 'Backends & Triple-Bootstrap', link: '/tooling/backends-and-selfhost' },
          { text: 'BitNet SIMD & GPU', link: '/tooling/bitnet-simd-and-gpu' },
          { text: 'Helonium UI (helo ui)', link: '/tooling/helonium-ui' },
          { text: 'Syntax Highlighting & IDE/AI Tooling', link: '/tooling/syntax-highlighting' },
        ],
      },
    ],
    search: {
      provider: 'local',
    },
    socialLinks: [
      { icon: 'github', link: 'https://github.com/Codernic-dev/helonium.dev' },
    ],
  },
  markdown: {
    languages: [
      {
        ...heloniumGrammar,
        name: 'helonium',
        aliases: ['hl'],
      },
    ],
  },
});
