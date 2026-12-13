// SPDX-License-Identifier: Apache-2.0

use super::leb128::read_u32_leb128;
use super::vm_interpreter::{handle_wasi_import, handle_web_import, VmState};
use super::vm_ops::eval_simple_op;
use super::vm_parser::{parse_wasm_bytes, ParsedModule};
use super::vm_skip::{scan_matching_else, scan_matching_end};

#[derive(Clone, Debug, Default)]
pub struct WasmRunOutcome {
    pub ret: Option<i64>,
    pub exit_code: i32,
    pub stdout: String,
    pub ui_trace: Vec<String>,
}

pub fn validate_and_run_wasm(wasm_bytes: &[u8], entry: &str, args: &[i64]) -> Result<WasmRunOutcome, String> {
    let module = parse_wasm_bytes(wasm_bytes)?;
    let mut state = VmState::new(4);
    for (off, seg) in &module.data_segments {
        let dest = *off as usize;
        if dest + seg.len() <= state.mem.len() {
            state.mem[dest..dest + seg.len()].copy_from_slice(seg);
        }
    }
    let target_idx = find_entry_func(&module, entry)?;
    let (ret, exit_code) = execute_module_func(&module, target_idx, args, &mut state)?;
    Ok(WasmRunOutcome { ret, exit_code, stdout: state.stdout, ui_trace: state.ui_trace })
}

fn find_entry_func(m: &ParsedModule, entry: &str) -> Result<usize, String> {
    for (name, kind, idx) in &m.exports {
        if *kind == 0 && (name == entry || (entry == "_start" && name == "main")) {
            return Ok(*idx as usize);
        }
    }
    m.exports.iter().find(|(_, k, _)| *k == 0).map(|(_, _, idx)| *idx as usize)
        .ok_or_else(|| format!("could not find entry function `{}` in WASM exports", entry))
}

fn execute_module_func(
    m: &ParsedModule, func_idx: usize, args: &[i64], state: &mut VmState,
) -> Result<(Option<i64>, i32), String> {
    if func_idx < m.imports.len() {
        let (mod_name, name, _) = &m.imports[func_idx];
        if mod_name == "wasi_snapshot_preview1" {
            let (r, code) = handle_wasi_import(name, args, state);
            return Ok((r, code.unwrap_or(0)));
        }
        let r = handle_web_import(name, args, state);
        return Ok((r, 0));
    }
    let code_idx = func_idx - m.imports.len();
    let body = m.code_bodies.get(code_idx).ok_or("code body missing")?;
    run_bytecode(body, args, m, state)
}

fn init_locals(body: &[u8], pc: &mut usize, args: &[i64]) -> Result<Vec<i64>, String> {
    let mut locals = args.to_vec();
    let local_decls = read_u32_leb128(body, pc)? as usize;
    for _ in 0..local_decls {
        let count = read_u32_leb128(body, pc)? as usize;
        let _ty = body[*pc]; *pc += 1;
        locals.resize(locals.len() + count, 0);
    }
    Ok(locals)
}

fn handle_ctrl_br(
    op: u8, body: &[u8], pc: &mut usize, stack: &mut Vec<i64>, ctrl: &mut Vec<(bool, usize, usize)>,
) -> Result<(), String> {
    let cond = if op == 0x0D { stack.pop().unwrap_or(0) != 0 } else { true };
    let depth = read_u32_leb128(body, pc)? as usize;
    if cond && depth < ctrl.len() {
        let target_idx = ctrl.len() - 1 - depth;
        let (is_loop, start_pc, end_pc) = ctrl[target_idx];
        ctrl.truncate(target_idx + if is_loop { 1 } else { 0 });
        *pc = if is_loop { start_pc } else { end_pc };
    }
    Ok(())
}

fn handle_br_table(
    body: &[u8], pc: &mut usize, stack: &mut Vec<i64>, ctrl: &mut Vec<(bool, usize, usize)>,
) -> Result<(), String> {
    let val = stack.pop().unwrap_or(0) as usize;
    let count = read_u32_leb128(body, pc)? as usize;
    let mut target_depth = None;
    for i in 0..count {
        let d = read_u32_leb128(body, pc)? as usize;
        if i == val { target_depth = Some(d); }
    }
    let default_d = read_u32_leb128(body, pc)? as usize;
    let depth = target_depth.unwrap_or(default_d);
    if depth < ctrl.len() {
        let target_idx = ctrl.len() - 1 - depth;
        let (is_loop, start_pc, end_pc) = ctrl[target_idx];
        ctrl.truncate(target_idx + if is_loop { 1 } else { 0 });
        *pc = if is_loop { start_pc } else { end_pc };
    }
    Ok(())
}

fn handle_block_and_if_op(
    op: u8, body: &[u8], pc: &mut usize, stack: &mut Vec<i64>, ctrl: &mut Vec<(bool, usize, usize)>,
) -> bool {
    if op == 0x02 || op == 0x03 {
        let _bt = body[*pc]; *pc += 1;
        ctrl.push((op == 0x03, *pc, scan_matching_end(body, *pc)));
        return true;
    }
    if op == 0x04 {
        let _bt = body[*pc]; *pc += 1;
        let cond = stack.pop().unwrap_or(0) != 0;
        let end_pc = scan_matching_end(body, *pc);
        let else_pc = scan_matching_else(body, *pc);
        if cond { ctrl.push((false, *pc, end_pc)); }
        else if let Some(ep) = else_pc { ctrl.push((false, ep, end_pc)); *pc = ep; }
        else { *pc = end_pc; }
        return true;
    }
    if op == 0x05 {
        if let Some((_, _, ep)) = ctrl.pop() { *pc = ep; }
        return true;
    }
    false
}

fn handle_call(
    body: &[u8], pc: &mut usize, m: &ParsedModule, stack: &mut Vec<i64>, state: &mut VmState,
) -> Result<(), String> {
    let callee = read_u32_leb128(body, pc)? as usize;
    let argc = get_call_argc(m, callee);
    let mut call_args = vec![0i64; argc];
    for slot in call_args.iter_mut().rev() { *slot = stack.pop().unwrap_or(0); }
    let (ret, _) = execute_module_func(m, callee, &call_args, state)?;
    if let Some(r) = ret { stack.push(r); }
    Ok(())
}

const MAX_VM_STEPS: usize = 5_000_000;

fn run_bytecode(
    body: &[u8], args: &[i64], m: &ParsedModule, state: &mut VmState,
) -> Result<(Option<i64>, i32), String> {
    let mut pc = 0usize;
    let mut locals = init_locals(body, &mut pc, args)?;
    let mut stack = Vec::<i64>::with_capacity(32);
    let mut ctrl = Vec::<(bool, usize, usize)>::new();
    let mut steps = 0usize;

    while pc < body.len() {
        steps += 1;
        if steps > MAX_VM_STEPS { return Err("WASM VM step budget exceeded".to_string()); }
        let op = body[pc]; pc += 1;
        if op == 0x0F { break; }
        if op == 0x0B { if ctrl.pop().is_none() { break; } continue; }
        if handle_block_and_if_op(op, body, &mut pc, &mut stack, &mut ctrl) { continue; }
        if op == 0x0C || op == 0x0D { handle_ctrl_br(op, body, &mut pc, &mut stack, &mut ctrl)?; continue; }
        if op == 0x0E { handle_br_table(body, &mut pc, &mut stack, &mut ctrl)?; continue; }
        if op == 0x10 { handle_call(body, &mut pc, m, &mut stack, state)?; continue; }
        if eval_simple_op(op, body, &mut pc, &mut locals, &mut stack, state)? { continue; }
        return Err(format!("unsupported wasm opcode 0x{:02x} at pc {}", op, pc - 1));
    }
    Ok((stack.pop(), 0))
}

fn get_call_argc(m: &ParsedModule, callee: usize) -> usize {
    let type_idx = if callee < m.imports.len() {
        m.imports[callee].2 as usize
    } else {
        let code_idx = callee - m.imports.len();
        m.func_types.get(code_idx).copied().unwrap_or(0) as usize
    };
    m.types.get(type_idx).map(|t| t.0.len()).unwrap_or(0)
}
