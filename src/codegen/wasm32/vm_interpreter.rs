// SPDX-License-Identifier: Apache-2.0

#[derive(Default)]
pub struct VmState {
    pub mem: Vec<u8>,
    pub globals: Vec<i64>,
    pub stdout: String,
    pub ui_trace: Vec<String>,
    pub next_node: i64,
}

impl VmState {
    pub fn new(pages: usize) -> Self {
        Self {
            mem: vec![0u8; pages.max(4) * 65536],
            globals: vec![131072, 196608, 0],
            stdout: String::new(),
            ui_trace: Vec::new(),
            next_node: 2,
        }
    }

    pub fn read_str(&self, ptr: usize, len: usize) -> String {
        let end = (ptr + len).min(self.mem.len());
        let slice = self.mem.get(ptr..end).unwrap_or(&[]);
        String::from_utf8_lossy(slice).to_string()
    }

    pub fn read_i32(&self, ptr: usize) -> i32 {
        if ptr + 4 <= self.mem.len() {
            i32::from_le_bytes(self.mem[ptr..ptr + 4].try_into().unwrap_or([0; 4]))
        } else {
            0
        }
    }

    pub fn write_i32(&mut self, ptr: usize, val: i32) {
        if ptr + 4 <= self.mem.len() {
            self.mem[ptr..ptr + 4].copy_from_slice(&val.to_le_bytes());
        }
    }

    pub fn read_i64(&self, ptr: usize) -> i64 {
        if ptr + 8 <= self.mem.len() {
            i64::from_le_bytes(self.mem[ptr..ptr + 8].try_into().unwrap_or([0; 8]))
        } else {
            0
        }
    }

    pub fn write_i64(&mut self, ptr: usize, val: i64) {
        if ptr + 8 <= self.mem.len() {
            self.mem[ptr..ptr + 8].copy_from_slice(&val.to_le_bytes());
        }
    }
}

pub fn handle_wasi_import(
    func_name: &str,
    args: &[i64],
    state: &mut VmState,
) -> (Option<i64>, Option<i32>) {
    if func_name == "fd_write" {
        let (_fd, iovs, count, nwritten) = (args[0], args[1] as usize, args[2] as usize, args[3] as usize);
        let mut written = 0usize;
        for i in 0..count {
            let base = iovs + i * 8;
            let ptr = state.read_i32(base) as usize;
            let len = state.read_i32(base + 4) as usize;
            state.stdout.push_str(&state.read_str(ptr, len));
            written += len;
        }
        state.write_i32(nwritten, written as i32);
        (Some(0), None)
    } else if func_name == "proc_exit" {
        (None, Some(args.first().copied().unwrap_or(0) as i32))
    } else {
        (Some(0), None)
    }
}

pub fn handle_dom_import(func_name: &str, args: &[i64], state: &mut VmState) -> Option<Option<i64>> {
    match func_name {
        "mount" => {
            let s = state.read_str(args[0] as usize, args[1] as usize);
            state.ui_trace.push(format!("mount({})", s));
            Some(Some(1))
        }
        "el" => {
            let s = state.read_str(args[0] as usize, args[1] as usize);
            let id = state.next_node;
            state.next_node += 1;
            state.ui_trace.push(format!("el({})", s));
            Some(Some(id))
        }
        "set_text" => {
            let s = state.read_str(args[1] as usize, args[2] as usize);
            state.ui_trace.push(format!("set_text({}, {})", args[0], s));
            Some(None)
        }
        "set_attr" => {
            let k = state.read_str(args[1] as usize, args[2] as usize);
            let v = state.read_str(args[3] as usize, args[4] as usize);
            state.ui_trace.push(format!("set_attr({}, {}, {})", args[0], k, v));
            Some(None)
        }
        "append" => {
            state.ui_trace.push(format!("append({}, {})", args[0], args[1]));
            Some(None)
        }
        _ => None,
    }
}

pub fn handle_canvas_and_log_import(
    func_name: &str,
    args: &[i64],
    state: &mut VmState,
) -> Option<i64> {
    match func_name {
        "canvas_clear" => {
            state.ui_trace.push(format!("canvas_clear({})", args[0]));
        }
        "canvas_rect" => {
            let f = |i: usize| f64::from_bits(args[i] as u64);
            state.ui_trace.push(format!("canvas_rect({}, {}, {}, {}, {})", args[0], f(1), f(2), f(3), f(4)));
        }
        "canvas_text" => {
            let s = state.read_str(args[1] as usize, args[2] as usize);
            let f = |i: usize| f64::from_bits(args[i] as u64);
            state.ui_trace.push(format!("canvas_text({}, \"{}\", {}, {})", args[0], s, f(3), f(4)));
        }
        "log_str" => {
            let s = state.read_str(args[0] as usize, args[1] as usize);
            state.stdout.push_str(&s);
            state.stdout.push('\n');
        }
        "log_i64" => {
            state.stdout.push_str(&args[0].to_string());
            state.stdout.push('\n');
        }
        _ => {}
    }
    None
}

pub fn handle_web_import(func_name: &str, args: &[i64], state: &mut VmState) -> Option<i64> {
    if let Some(res) = handle_dom_import(func_name, args, state) {
        return res;
    }
    handle_canvas_and_log_import(func_name, args, state)
}


