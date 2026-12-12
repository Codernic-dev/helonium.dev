# Real-Time WebSocket and Wasm Reactive UI

Helonium provides unified systems ergonomics across both backend daemon processes and frontend browser targets. This use case explores building a real-time event broker communicating with a reactive WebAssembly UI compiled with `helo build --target wasm32-web`, alongside hot-reloadable plugin capsules.

## RFC 6455 WebSocket Protocol Engine

The `ws` module offers both pure RFC 6455 frame codecs and network channel primitives requiring `CAP_NET`.

```hl
#[capabilities("net")]
fn run_websocket_broker(endpoint: str) -> Result<i64, str> {
    // Connect to upstream streaming source
    let channel: i64 = ws::connect(endpoint);
    if channel <= 0 {
        return Err("Unable to establish WebSocket connection");
    }

    // Broadcast registration frame
    let reg_msg: str = "{\"event\": \"subscribe\", \"topic\": \"telemetry\"}";
    let sent: bool = ws::send(channel, reg_msg);
    if !sent {
        ws::close(channel);
        return Err("Failed to send subscription packet");
    }

    // Receive incoming stream frame
    let raw_payload: str = ws::recv(channel);
    let event: Json = json::parse(raw_payload);
    if event.is_valid() {
        let topic: str = event.get_str("topic");
        let val: f64 = event.get_f64("value");
    }

    ws::close(channel);
    Ok(0)
}
```

### Low-Level Handshake and Frame Codecs

For custom protocol bridges or gateway proxies, Helonium exposes pure cryptographic handshake calculation and framing without network I/O:

```hl
fn handle_upgrade_handshake(sec_ws_key: str) -> str {
    // Pure calculation: SHA-1 hashing of (key + RFC-6455 GUID) in base64
    ws::accept_key(sec_ws_key)
}

fn encode_outbound_packet(text: str, client_masked: bool) -> Bytes {
    ws::frame_encode_text(text, client_masked)
}

fn decode_inbound_packet(frame: &Bytes) -> str {
    ws::frame_decode_text(frame)
}
```

## Reactive WebAssembly UI (`wasm32-web`)

Helonium compiles directly to WebAssembly with zero C runtime dependencies. The `ui` standard module interfaces directly with DOM nodes and canvas contexts under the `CAP_UI` capability grant.

```hl
#[capabilities("ui")]
fn render_dashboard(root_selector: str, metric_value: f64) -> i64 {
    // Mount root container
    let container: i64 = ui::mount(root_selector);
    ui::set_attr(container, "class", "telemetry-panel");

    // Header element
    let title_el: i64 = ui::el("h2");
    ui::set_text(title_el, "Cluster Telemetry");
    ui::append(container, title_el);

    // Value display
    let badge_el: i64 = ui::el("div");
    ui::set_attr(badge_el, "class", "metric-badge");
    ui::set_text(badge_el, "Current Load: " + metric_value.to_str() + "%");
    ui::append(container, badge_el);

    // Dynamic 2D Canvas rendering
    let canvas_el: i64 = ui::el("canvas");
    ui::set_attr(canvas_el, "width", "400");
    ui::set_attr(canvas_el, "height", "100");
    ui::append(container, canvas_el);

    ui::canvas_clear(canvas_el);
    ui::canvas_rect(canvas_el, 0.0, 0.0, 400.0, 100.0);
    ui::canvas_text(canvas_el, "Real-Time Gauge", 20.0, 50.0);

    container
}
```

### Compiling to WebAssembly

To compile the Helonium reactive component for WebAssembly execution:

```bash
helo build --target wasm32-web --release -o dist/app.wasm
```

The resulting `.wasm` binary has zero runtime overhead (< 35 KB) and can be instantiated directly by modern browsers.

## Zero-Downtime Hot-Plugin Capsules (`.hplug`)

Helonium supports dynamic modular extensions via sealed plugin capsules. Plugins implement standard ports and can be loaded or reloaded during runtime without terminating the host process.

```hl
port MetricFilterPort {
    fn filter(input: f64) -> f64;
}

struct EngineContext {
    filter_plugin: Plugin<MetricFilterPort>,
}

#[capabilities("fs")]
fn reload_plugin(ctx: &mut EngineContext, plugin_path: str) -> bool {
    // Hot-reload capsule in place with verified capability boundary
    ctx.filter_plugin.reload(plugin_path)
}
```

### Building Plugin Capsules

Plugin modules are compiled into isolated capsules containing pre-computed capability manifests:

```bash
helo pack --capsule src/plugins/kalman_filter.hl -o kalman.hplug
```

When loaded via `Plugin::<Port>::load("kalman.hplug")`, the runtime validates cryptographic signatures and ensures the capsule cannot exceed the host process's capability grants.

## Summary Checklist

- **WebSocket Protocol**: Use `ws::accept_key` and frame codecs for pure manipulation, `ws::connect` for live network communication.
- **WebAssembly Target**: Build with `--target wasm32-web` to eliminate C runtime baggage.
- **Dynamic Extensibility**: Package hot-swappable plugins using `.hplug` capsules to retain deterministic zero-downtime execution.
