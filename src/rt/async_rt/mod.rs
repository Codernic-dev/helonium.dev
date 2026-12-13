// SPDX-License-Identifier: Apache-2.0

pub mod channel;
pub mod mutex_slab;
pub mod sync_slab;
pub mod task;

use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::rt::containers::staging;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::{alloc_rt_str, RtOp};

pub use channel::{channels, recv_pair, ChanPair};
pub use task::{await_multi, await_scalar, await_str, spawn_closure_task, spawn_task, tasks, TaskResult};

fn handle_opt_slots(opt: Option<Vec<u64>>) -> u64 {
    if let Some(slots) = opt {
        staging::stage_set(&slots);
        1
    } else {
        staging::stage_clear();
        0
    }
}

fn dispatch_chan(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let set_ret = |i: usize, v: u64| write_ret(rets_ptr, i, v);
    match op {
        x if x == RtOp::ChanNew as u64 => channel::new_chan(),
        x if x == RtOp::ChanBounded as u64 => channel::new_chan_with_cap(a(0) as usize),
        x if x == RtOp::ChanSendScalar as u64 => { channel::send_scalar(a(0) as usize, a(1)); 0 }
        x if x == RtOp::ChanRecvScalar as u64 => channel::recv_pair(a(0) as usize).0,
        x if x == RtOp::ChanSendStr as u64 => { channel::send_str(a(0) as usize, a(1), a(2)); 0 }
        x if x == RtOp::ChanRecvStr as u64 => {
            let (p, l) = channel::recv_pair(a(0) as usize);
            set_ret(0, p); set_ret(1, l); 0
        }
        x if x == RtOp::ChanTrySendScalar as u64 => u64::from(channel::send_slots(a(0) as usize, vec![a(1), 0], false)),
        x if x == RtOp::ChanTrySendStr as u64 => {
            let s = slice_to_str(a(1), a(2)).to_owned();
            let (p, l) = alloc_rt_str(s);
            u64::from(channel::send_slots(a(0) as usize, vec![p, l], false))
        }
        x if x == RtOp::ChanTrySendMulti as u64 => u64::from(channel::send_slots(a(0) as usize, staging::stage_take(), false)),
        x if x == RtOp::ChanTryRecv as u64 => handle_opt_slots(channel::try_recv_slots(a(0) as usize)),
        x if x == RtOp::ChanRecvTimeout as u64 => handle_opt_slots(channel::recv_timeout_slots(a(0) as usize, a(1))),
        x if x == RtOp::ChanRecvOpt as u64 => handle_opt_slots(channel::recv_slots(a(0) as usize)),
        x if x == RtOp::ChanClose as u64 => { channel::close_chan(a(0) as usize); 0 }
        x if x == RtOp::ChanIsClosed as u64 => u64::from(channel::is_closed(a(0) as usize)),
        x if x == RtOp::ChanLen as u64 => channel::chan_len(a(0) as usize) as u64,
        x if x == RtOp::ChanIsEmpty as u64 => u64::from(channel::chan_len(a(0) as usize) == 0),
        _ => dispatch_sync(op, args_ptr, rets_ptr),
    }
}

fn dispatch_sync(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::SharedNew as u64 => sync_slab::shared_new(staging::stage_take()),
        x if x == RtOp::SharedGet as u64 => stage_slots_ret(sync_slab::shared_get(a(0))),
        x if x == RtOp::SharedSet as u64 => { sync_slab::shared_set(a(0), staging::stage_take()); 0 }
        x if x == RtOp::SharedWith as u64 => sync_slab::shared_with(args_ptr, rets_ptr),
        x if x == RtOp::SharedClone as u64 => mutex_slab::shared_clone(a(0)),
        x if x == RtOp::SharedStrongCount as u64 => mutex_slab::shared_strong_count(a(0)),
        x if x == RtOp::RwLockNew as u64 => sync_slab::rwlock_new(staging::stage_take()),
        x if x == RtOp::RwLockGet as u64 => stage_slots_ret(sync_slab::rwlock_get(a(0))),
        x if x == RtOp::RwLockSet as u64 => { sync_slab::rwlock_set(a(0), staging::stage_take()); 0 }
        x if x == RtOp::RwLockRead as u64 => sync_slab::rwlock_access(args_ptr, rets_ptr, false),
        x if x == RtOp::RwLockWrite as u64 => sync_slab::rwlock_access(args_ptr, rets_ptr, true),
        x if x == RtOp::RwLockClone as u64 => mutex_slab::rwlock_clone(a(0)),
        x if x == RtOp::RwLockTryRead as u64 => handle_opt_slots(mutex_slab::rwlock_try_read(a(0))),
        x if x == RtOp::RwLockTryWrite as u64 => u64::from(mutex_slab::rwlock_try_write(a(0), staging::stage_take())),
        x if x == RtOp::ClosureAllocEnv as u64 => sync_slab::alloc_closure_env(staging::stage_take()),
        x if x == RtOp::HeapClonePtr as u64 => sync_slab::heap_clone_ptr(a(0), a(1) as usize),
        _ => dispatch_mutex(op, args_ptr, rets_ptr),
    }
}

fn stage_slots_ret(s: Vec<u64>) -> u64 {
    staging::stage_set(&s);
    s.first().copied().unwrap_or(0)
}

fn dispatch_mutex(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::MutexNew as u64 => mutex_slab::mutex_new(staging::stage_take()),
        x if x == RtOp::MutexGet as u64 => stage_slots_ret(mutex_slab::mutex_get(a(0))),
        x if x == RtOp::MutexSet as u64 => { mutex_slab::mutex_set(a(0), staging::stage_take()); 0 }
        x if x == RtOp::MutexSwap as u64 => stage_slots_ret(mutex_slab::mutex_swap(a(0), staging::stage_take())),
        x if x == RtOp::MutexTryGet as u64 => handle_opt_slots(mutex_slab::mutex_try_get(a(0))),
        x if x == RtOp::MutexClone as u64 => mutex_slab::mutex_clone(a(0)),
        x if x == RtOp::MutexIsPoisoned as u64 => u64::from(mutex_slab::mutex_is_poisoned(a(0))),
        x if x == RtOp::MutexFetchAdd as u64 => mutex_slab::mutex_fetch_add(a(0), a(1) as i64) as u64,
        x if x == RtOp::MutexWith as u64 => mutex_slab::mutex_with(args_ptr, rets_ptr),
        _ => 0,
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let set_ret = |i: usize, v: u64| write_ret(rets_ptr, i, v);
    match op {
        x if x == RtOp::AsyncSleepMs as u64 => { thread::sleep(Duration::from_millis(a(0))); 0 }
        x if x == RtOp::AsyncNowMs as u64 => SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        x if x == RtOp::AsyncSpawn as u64 => task::spawn_task(args_ptr),
        x if x == RtOp::AsyncSpawnClosure as u64 => task::spawn_closure_task(args_ptr),
        x if x == RtOp::AsyncTaskIsDone as u64 => u64::from(task::is_done(a(0) as usize)),
        x if x == RtOp::AsyncNumCpus as u64 => crate::sys_limits::SystemBudget::for_host().max_worker_threads as u64,
        x if x == RtOp::AsyncYieldNow as u64 => { thread::yield_now(); 0 }
        x if x == RtOp::AsyncAwaitScalar as u64 => task::await_scalar(a(0) as usize),
        x if x == RtOp::AsyncAwaitStr as u64 => {
            let (p, l) = task::await_str(a(0) as usize);
            set_ret(0, p); set_ret(1, l); 0
        }
        x if x == RtOp::AsyncAwaitTimeoutMs as u64 => handle_opt_slots(task::await_timeout_ms(a(0) as usize, a(1) as i64)),
        _ => dispatch_chan(op, args_ptr, rets_ptr),
    }
}
