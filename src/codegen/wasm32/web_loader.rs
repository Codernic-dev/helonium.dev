// SPDX-License-Identifier: Apache-2.0

const LOADER_TEMPLATE: &str = concat!(
    "export async function instantiateHelo(wasmSource, userImports = {}) {\n",
    "  const isNode = typeof process !== 'undefined' && process.versions && process.versions.node;\n",
    "  let wasmBytes = wasmSource;\n",
    "  if (typeof wasmSource === 'string' || wasmSource instanceof URL) {\n",
    "    if (isNode) { const fs = await import('fs/promises'); wasmBytes = await fs.readFile(wasmSource); }\n",
    "    else { const resp = await fetch(wasmSource); wasmBytes = await resp.arrayBuffer(); }\n",
    "  }\n",
    "  let wasmMem = null;\n",
    "  const td = new TextDecoder('utf-8');\n",
    "  const readStr = (p, l) => td.decode(new Uint8Array(wasmMem.buffer, Number(p), Number(l)));\n",
    "  const nodes = [null];\n",
    "  const nodeOf = (h) => nodes[Number(h)];\n",
    "  const helo_ui = {\n",
    "    mount(p, l) { const s = readStr(p, l); const el = typeof document !== 'undefined' ? document.querySelector(s) : { tag: s, attrs: {}, children: [] }; nodes.push(el); return BigInt(nodes.length - 1); },\n",
    "    el(p, l) { const t = readStr(p, l); const el = typeof document !== 'undefined' ? document.createElement(t) : { tag: t, attrs: {}, children: [] }; nodes.push(el); return BigInt(nodes.length - 1); },\n",
    "    set_text(h, p, l) { const n = nodeOf(h); if (n) n.textContent = readStr(p, l); },\n",
    "    set_attr(h, kp, kl, vp, vl) { const n = nodeOf(h); if (n) { const [k, v] = [readStr(kp, kl), readStr(vp, vl)]; if (n.setAttribute) n.setAttribute(k, v); else n.attrs[k] = v; } },\n",
    "    append(ph, ch) { const [p, c] = [nodeOf(ph), nodeOf(ch)]; if (p && c) { if (p.appendChild) p.appendChild(c); else p.children.push(c); } },\n",
    "    canvas_clear(h) { const c = nodeOf(h); if (c && c.clearRect) c.clearRect(0, 0, c.canvas.width, c.canvas.height); },\n",
    "    canvas_rect(h, x, y, w, hg) { const c = nodeOf(h); if (c && c.fillRect) c.fillRect(x, y, w, hg); },\n",
    "    canvas_text(h, p, l, x, y) { const c = nodeOf(h); if (c && c.fillText) c.fillText(readStr(p, l), x, y); },\n",
    "    log_str(p, l) { console.log(readStr(p, l)); },\n",
    "    log_i64(v) { console.log(v.toString()); },\n",
    "  };\n",
    "  const importObj = { helo_ui, ...userImports };\n",
    "  const { instance } = await WebAssembly.instantiate(wasmBytes, importObj);\n",
    "  wasmMem = instance.exports.memory;\n",
    "  return { instance, memory: wasmMem, exports: instance.exports };\n",
    "}\nexport default instantiateHelo;\n"
);

pub fn generate_web_mjs_loader(wasm_file_name: &str) -> String {
    format!("// Helonium Loader for {}\n{}", wasm_file_name, LOADER_TEMPLATE)
}

pub fn generate_webgpu_mjs_loader(wgsl_file_name: &str, entry_point: &str) -> String {
    format!(
        concat!(
            "// Helonium WebGPU Loader for {wgsl}\n",
            "export async function createHeloGpuPipeline(wgslUrl = '{wgsl}', entry = '{entry}') {{\n",
            "  if (typeof navigator === 'undefined' || !navigator.gpu) throw new Error('WebGPU unavailable');\n",
            "  const adapter = await navigator.gpu.requestAdapter();\n",
            "  if (!adapter) throw new Error('No WebGPU adapter found');\n",
            "  const device = await adapter.requestDevice();\n",
            "  const code = await (await fetch(wgslUrl)).text();\n",
            "  const module = device.createShaderModule({{ code }});\n",
            "  const pipeline = device.createComputePipeline({{ layout: 'auto', compute: {{ module, entryPoint: entry }} }});\n",
            "  return {{ device, pipeline }};\n",
            "}}\nexport default createHeloGpuPipeline;\n"
        ),
        wgsl = wgsl_file_name,
        entry = entry_point,
    )
}
