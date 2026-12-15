// SPDX-License-Identifier: Apache-2.0

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use super::func_attrs::FuncSummaries;
use crate::ir::IrFunc;

type PassFn = fn(&mut IrFunc, &FuncSummaries);

struct Job {
    chunk: Vec<IrFunc>,
    summaries: Arc<FuncSummaries>,
    pass: PassFn,
}

struct Worker {
    tx: Sender<Job>,
    rx: Receiver<Vec<IrFunc>>,
}

struct Pool {
    workers: Vec<Worker>,
}

impl Pool {
    fn new() -> Self {
        let total = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(16);
        let mut workers = Vec::with_capacity(total.saturating_sub(1));
        for _ in 1..total {
            let (tx_job, rx_job) = channel::<Job>();
            let (tx_done, rx_done) = channel::<Vec<IrFunc>>();
            std::thread::spawn(move || {
                while let Ok(mut job) = rx_job.recv() {
                    for f in &mut job.chunk {
                        (job.pass)(f, &job.summaries);
                    }
                    if tx_done.send(job.chunk).is_err() {
                        break;
                    }
                }
            });
            workers.push(Worker { tx: tx_job, rx: rx_done });
        }
        Self { workers }
    }
}

static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();

fn run_seq(funcs: &mut [IrFunc], summaries: &FuncSummaries, pass: PassFn) {
    for f in funcs { pass(f, summaries); }
}

pub(super) fn par_each_func(funcs: &mut Vec<IrFunc>, summaries: &Arc<FuncSummaries>, pass: PassFn) {
    let total_insts: usize = funcs.iter().map(|f| f.insts.len()).sum();
    if funcs.len() < 4 || total_insts < 256 {
        run_seq(funcs, summaries, pass);
        return;
    }
    let pool = POOL.get_or_init(|| Mutex::new(Pool::new()));
    let Ok(guard) = pool.try_lock() else {
        run_seq(funcs, summaries, pass);
        return;
    };
    let n_threads = (guard.workers.len() + 1).min(funcs.len()).min((total_insts / 128).max(1));
    if n_threads <= 1 {
        drop(guard);
        run_seq(funcs, summaries, pass);
        return;
    }
    let mut owned = std::mem::take(funcs);
    let chunk_size = owned.len().div_ceil(n_threads);
    let mut active = 0usize;
    for w in (1..n_threads).rev() {
        let at = w * chunk_size;
        if at >= owned.len() { continue; }
        let chunk = owned.split_off(at);
        let job = Job { chunk, summaries: Arc::clone(summaries), pass };
        if guard.workers[w - 1].tx.send(job).is_ok() {
            active = active.max(w);
        }
    }
    run_seq(&mut owned, summaries, pass);
    for w in 1..=active {
        if let Ok(done) = guard.workers[w - 1].rx.recv() {
            owned.extend(done);
        }
    }
    *funcs = owned;
}
