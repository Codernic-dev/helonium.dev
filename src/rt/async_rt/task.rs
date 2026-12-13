// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::rt::alloc_rt_str;
use crate::rt::ffi::{call_task_trampoline, read_arg, slice_to_str};

pub enum TaskResult {
    Scalar(u64),
    Pair(u64, u64),
    Multi(Vec<u64>),
}

pub struct TaskSync {
    pub done: AtomicBool,
    pub lock: Mutex<bool>,
    pub cv: Condvar,
}

impl TaskSync {
    fn new(done: bool) -> Arc<Self> {
        Arc::new(Self { done: AtomicBool::new(done), lock: Mutex::new(done), cv: Condvar::new() })
    }
    fn mark_done(&self) {
        self.done.store(true, Ordering::Release);
        if let Ok(mut g) = self.lock.lock() { *g = true; self.cv.notify_all(); }
    }
}

pub struct TaskEntry {
    pub handle: Option<JoinHandle<TaskResult>>,
    pub sync: Arc<TaskSync>,
}

static TASKS: OnceLock<Mutex<Vec<TaskEntry>>> = OnceLock::new();

pub fn tasks() -> &'static Mutex<Vec<TaskEntry>> {
    TASKS.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(TaskEntry { handle: None, sync: TaskSync::new(true) });
        Mutex::new(v)
    })
}

enum SpawnArg {
    Scalar(u64),
    Str(u64, u64),
    Agg(Vec<u64>),
}

fn collect_spawn_args(args_ptr: usize, param_count: usize, mask: u64) -> Vec<SpawnArg> {
    let mut cursor = 5usize;
    let mut captured = Vec::with_capacity(param_count);
    for i in 0..param_count {
        if (mask & (1u64 << i)) != 0 {
            let s = slice_to_str(read_arg(args_ptr, cursor), read_arg(args_ptr, cursor + 1)).to_owned();
            let (p, l) = alloc_rt_str(s);
            captured.push(SpawnArg::Str(p, l));
            cursor += 2;
        } else if (mask & (1u64 << (i + 16))) != 0 {
            let ptr = read_arg(args_ptr, cursor) as usize;
            let slots = read_arg(args_ptr, cursor + 1) as usize;
            let mut copy = Vec::with_capacity(slots);
            for s in 0..slots { copy.push(read_arg(ptr, s)); }
            captured.push(SpawnArg::Agg(copy));
            cursor += 2;
        } else {
            captured.push(SpawnArg::Scalar(read_arg(args_ptr, cursor)));
            cursor += 1;
        }
    }
    captured
}

fn push_task_entry(handle: JoinHandle<TaskResult>, sync: Arc<TaskSync>) -> u64 {
    let mut g = tasks().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(TaskEntry { handle: Some(handle), sync });
    id
}

pub fn spawn_task(args_ptr: usize) -> u64 {
    let tramp_addr = read_arg(args_ptr, 0) as usize;
    let fn_addr = read_arg(args_ptr, 1) as usize;
    let returns_agg = read_arg(args_ptr, 2) != 0;
    let param_count = read_arg(args_ptr, 3) as usize;
    let captured = collect_spawn_args(args_ptr, param_count, read_arg(args_ptr, 4));
    let sync = TaskSync::new(false);
    let sync_bg = Arc::clone(&sync);
    let handle = thread::spawn(move || {
        let res = run_captured_task(tramp_addr, fn_addr, returns_agg, captured);
        sync_bg.mark_done();
        res
    });
    push_task_entry(handle, sync)
}

fn run_captured_task(
    tramp_addr: usize,
    fn_addr: usize,
    returns_agg: bool,
    captured: Vec<SpawnArg>,
) -> TaskResult {
    let mut sret_buf = vec![0u64; if returns_agg { 64 } else { 4 }];
    let mut pair_out = [0u64; 4];
    let mut str_slots: Vec<[u64; 2]> = Vec::with_capacity(captured.len());
    let mut agg_bufs: Vec<Vec<u64>> = Vec::new();
    let mut ir_args: Vec<u64> = Vec::with_capacity((captured.len() + 1).max(16));
    if returns_agg { ir_args.push(sret_buf.as_mut_ptr() as usize as u64); }
    for item in captured {
        match item {
            SpawnArg::Scalar(v) => ir_args.push(v),
            SpawnArg::Str(p, l) => {
                str_slots.push([p, l]);
                ir_args.push(str_slots.last().map_or(0, |s| s.as_ptr() as usize as u64));
            }
            SpawnArg::Agg(buf) => {
                agg_bufs.push(buf);
                ir_args.push(agg_bufs.last().map_or(0, |b| b.as_ptr() as usize as u64));
            }
        }
    }
    if ir_args.len() < 16 { ir_args.resize(16, 0); }
    let r = call_task_trampoline(tramp_addr, fn_addr, &ir_args, &mut pair_out);
    if returns_agg { TaskResult::Multi(sret_buf) } else { TaskResult::Scalar(r) }
}

pub fn spawn_closure_task(args_ptr: usize) -> u64 {
    let (tramp, fn_addr, env_ptr) = (read_arg(args_ptr, 0) as usize, read_arg(args_ptr, 1) as usize, read_arg(args_ptr, 2));
    let (returns_agg, ret_slots) = (read_arg(args_ptr, 3) != 0, (read_arg(args_ptr, 4) as usize).max(1));
    let sync = TaskSync::new(false);
    let sync_bg = Arc::clone(&sync);
    let handle = thread::spawn(move || {
        let mut sret_buf = vec![0u64; ret_slots.max(4)];
        let (mut pair_out, mut ir_args) = ([0u64; 4], [0u64; 16]);
        let res = if returns_agg {
            ir_args[0] = sret_buf.as_mut_ptr() as usize as u64;
            ir_args[1] = env_ptr;
            let _ = call_task_trampoline(tramp, fn_addr, &ir_args, &mut pair_out);
            sret_buf.truncate(ret_slots);
            TaskResult::Multi(sret_buf)
        } else {
            ir_args[0] = env_ptr;
            TaskResult::Scalar(call_task_trampoline(tramp, fn_addr, &ir_args, &mut pair_out))
        };
        sync_bg.mark_done();
        res
    });
    push_task_entry(handle, sync)
}

pub fn is_done(th: usize) -> bool {
    tasks().lock().unwrap_or_else(|e| e.into_inner()).get(th).is_some_and(|e| e.sync.done.load(Ordering::Acquire))
}

fn take_task_handle(th: usize) -> Option<JoinHandle<TaskResult>> {
    tasks().lock().unwrap_or_else(|e| e.into_inner()).get_mut(th).and_then(|e| e.handle.take())
}

fn task_result_slots(res: TaskResult) -> Vec<u64> {
    match res {
        TaskResult::Multi(v) => v,
        TaskResult::Pair(a, b) => vec![a, b],
        TaskResult::Scalar(v) => vec![v],
    }
}

pub fn await_timeout_ms(th: usize, timeout_ms: i64) -> Option<Vec<u64>> {
    let sync = tasks().lock().unwrap_or_else(|e| e.into_inner()).get(th).map(|e| Arc::clone(&e.sync))?;
    if !sync.done.load(Ordering::Acquire) {
        if timeout_ms <= 0 { return None; }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let mut g = sync.lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*g {
            let rem = deadline.checked_duration_since(Instant::now())?;
            let (ng, r) = sync.cv.wait_timeout(g, rem).unwrap_or_else(|e| e.into_inner());
            g = ng;
            if r.timed_out() && !*g { return None; }
        }
    }
    take_task_handle(th)?.join().ok().map(task_result_slots)
}

pub fn await_scalar(th: usize) -> u64 {
    await_multi(th).into_iter().next().unwrap_or(0)
}

pub fn await_str(th: usize) -> (u64, u64) {
    let s = await_multi(th);
    (s.first().copied().unwrap_or(0), s.get(1).copied().unwrap_or(0))
}

pub fn await_multi(th: usize) -> Vec<u64> {
    take_task_handle(th).and_then(|h| h.join().ok()).map(task_result_slots).unwrap_or_default()
}
