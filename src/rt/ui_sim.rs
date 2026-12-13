// SPDX-License-Identifier: Apache-2.0

use std::sync::Mutex;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

#[derive(Clone, Debug, Default)]
struct UiNode {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    children: Vec<usize>,
}

#[derive(Default)]
struct UiSceneState {
    nodes: Vec<UiNode>,
    canvas_events: Vec<String>,
}

static UI_STATE: Mutex<Option<UiSceneState>> = Mutex::new(None);

fn with_state<R, F: FnOnce(&mut UiSceneState) -> R>(f: F) -> R {
    let mut lock = UI_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = lock.get_or_insert_with(UiSceneState::default);
    f(state)
}

fn alloc_node(tag: String) -> usize {
    with_state(|s| {
        let id = s.nodes.len();
        s.nodes.push(UiNode {
            tag,
            text: String::new(),
            attrs: Vec::new(),
            children: Vec::new(),
        });
        id
    })
}

fn render_node_html(nodes: &[UiNode], idx: usize) -> String {
    let Some(node) = nodes.get(idx) else { return String::new(); };
    let mut out = String::with_capacity(64);
    out.push('<');
    out.push_str(&node.tag);
    for (k, v) in &node.attrs {
        use std::fmt::Write;
        let _ = write!(out, " {}=\"{}\"", k, v);
    }
    out.push('>');
    if !node.text.is_empty() {
        out.push_str(&node.text);
    }
    for &ch in &node.children {
        out.push_str(&render_node_html(nodes, ch));
    }
    use std::fmt::Write;
    let _ = write!(out, "</{}>", node.tag);
    out
}

pub fn render_html(root_id: i64) -> String {
    with_state(|s| render_node_html(&s.nodes, (root_id as usize).saturating_sub(1)))
}

fn dispatch_dom_mutate(op: u64, args_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let s = |i: usize| slice_to_str(a(i), a(i + 1));
    if op == RtOp::UiSetText as u64 {
        let (id, text) = (a(0) as usize, s(1));
        with_state(|st| if let Some(n) = st.nodes.get_mut(id.saturating_sub(1)) { n.text = text.to_string(); });
    } else if op == RtOp::UiSetAttr as u64 {
        let (id, k, v) = (a(0) as usize, s(1), s(3));
        with_state(|st| if let Some(n) = st.nodes.get_mut(id.saturating_sub(1)) {
            if let Some(pos) = n.attrs.iter().position(|(ek, _)| ek == k) { n.attrs[pos].1 = v.to_string(); }
            else { n.attrs.push((k.to_string(), v.to_string())); }
        });
    } else if op == RtOp::UiAppend as u64 {
        let (p, c) = (a(0) as usize, a(1) as usize);
        with_state(|st| if let Some(pn) = st.nodes.get_mut(p.saturating_sub(1)) { pn.children.push(c.saturating_sub(1)); });
    }
    0
}

fn dispatch_canvas(op: u64, args_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let f = |i: usize| f64::from_bits(a(i));
    with_state(|st| {
        if op == RtOp::UiCanvasClear as u64 {
            st.canvas_events.push(format!("clear({})", a(0)));
        } else if op == RtOp::UiCanvasRect as u64 {
            st.canvas_events.push(format!("rect({}, {}, {}, {}, {})", a(0), f(1), f(2), f(3), f(4)));
        } else if op == RtOp::UiCanvasText as u64 {
            let txt = slice_to_str(a(1), a(2));
            st.canvas_events.push(format!("text({}, \"{}\", {}, {})", a(0), txt, f(3), f(4)));
        }
    });
    0
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let s = |i: usize| slice_to_str(a(i), a(i + 1));
    if op == RtOp::UiMount as u64 {
        let sel = s(0);
        let id = alloc_node("div".to_string());
        if let Some(id_attr) = sel.strip_prefix('#') {
            with_state(|st| st.nodes[id].attrs.push(("id".into(), id_attr.into())));
        }
        return (id + 1) as u64;
    }
    if op == RtOp::UiEl as u64 {
        return (alloc_node(s(0).to_string()) + 1) as u64;
    }
    if op == RtOp::UiRenderHtml as u64 {
        let (p, l) = alloc_rt_str(render_html(a(0) as i64));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if op >= (RtOp::UiCanvasClear as u64) && op <= (RtOp::UiCanvasText as u64) {
        return dispatch_canvas(op, args_ptr);
    }
    dispatch_dom_mutate(op, args_ptr)
}
