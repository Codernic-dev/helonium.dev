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
  description: 'Capability-Safe & AI-Native Systems Language (v2.2.0)',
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
      { text: 'Start Here', link: '/guide/getting-started' },
      { text: 'CIDD', link: '/guide/cidd' },
      { text: 'Download', link: '/guide/download' },
      { text: 'Helonium UI', link: '/tooling/helonium-ui' },
      { text: 'Stdlib', link: '/stdlib/data-and-regex' },
      { text: 'Tooling', link: '/tooling/cli-and-packaging' },
    ],
    sidebar: [
      {
        text: '1. Start Here',
        collapsed: false,
        items: [
          { text: 'Why Helonium?', link: '/why-helonium' },
          { text: 'CIDD Methodology', link: '/guide/cidd' },
          { text: 'Download & Install', link: '/guide/download' },
          { text: 'Getting Started (5-Min Tour)', link: '/guide/getting-started' },
          { text: 'Language Syntax', link: '/guide/language-syntax' },
          { text: 'Reproducible Benchmarks', link: '/guide/benchmarks' },
          { text: 'AI Coding Agent Benchmark', link: '/guide/ai-agent-benchmark' },
        ],
      },
      {
        text: '2. Core Architecture & Safety',
        collapsed: false,
        items: [
          { text: 'Capabilities & Clean Architecture', link: '/guide/capabilities-and-architecture' },
          { text: 'Security, Signing & Sandboxing', link: '/guide/security-and-sandboxing' },
          { text: 'Security, Proofs & Test Matrix', link: '/guide/security-and-proofs-matrix' },
          { text: 'Oracles Reference (O001–O708)', link: '/guide/oracles-reference' },
          { text: 'AI Agents, Typed Holes & Traces', link: '/guide/ai-dna-and-rlvr' },
        ],
      },
      {
        text: '3. Helonium UI',
        collapsed: false,
        items: [
          { text: 'Helonium UI Step-by-Step Tutorial', link: '/tooling/helonium-ui' },
          { text: 'Realtime WebSocket & Wasm UI', link: '/use-cases/realtime-websocket-and-wasm-ui' },
        ],
      },
      {
        text: '4. Standard Library',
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
        text: '5. Production Examples & Tooling',
        collapsed: false,
        items: [
          { text: 'Multi-Project Case Studies', link: '/guide/production-case-studies' },
          { text: 'Authenticated API Service', link: '/use-cases/authenticated-api-service' },
          { text: 'Fullstack SaaS Reference', link: '/use-cases/saas-fullstack-reference' },
          { text: 'Clean Architecture & Testing', link: '/use-cases/clean-architecture-and-testing' },
          { text: 'AI, SIMD Kernels & C FFI', link: '/use-cases/gpu-deming-ai-and-c-ffi' },
          { text: 'Agent Gateway (helo mcp)', link: '/tooling/agent-gateway-mcp' },
          { text: 'CLI & Packaging', link: '/tooling/cli-and-packaging' },
          { text: 'Redistributable SDKs & Bindgen', link: '/tooling/sdk-and-bindgen' },
          { text: 'Native Backends & Self-Hosting', link: '/tooling/backends-and-selfhost' },
          { text: 'Ternary SIMD & GPU Kernels', link: '/tooling/bitnet-simd-and-gpu' },
          { text: 'Syntax Highlighting & IDE Setup', link: '/tooling/syntax-highlighting' },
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
