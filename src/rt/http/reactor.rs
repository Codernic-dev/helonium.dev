// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, VecDeque};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use crate::rt::ffi::call_extern_c_i64;

struct ParkedConn {
    stream: TcpStream,
    parked_at: Instant,
}

#[cfg(target_os = "linux")]
#[cfg_attr(target_arch = "x86_64", repr(C, packed))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy, Default)]
struct EpollEvent {
    events: u32,
    data: u64,
}

#[cfg(target_os = "linux")]
const EPOLL_CLOEXEC: u64 = 0x80000;
#[cfg(target_os = "linux")]
const EPOLL_CTL_ADD: u64 = 1;
#[cfg(target_os = "linux")]
const EPOLL_CTL_DEL: u64 = 2;
#[cfg(target_os = "linux")]
const EPOLL_CTL_MOD: u64 = 3;
#[cfg(target_os = "linux")]
const EPOLLIN_SHOT: u32 = 0x001 | 0x008 | 0x010 | (1u32 << 30);

pub(super) struct IdleReactor {
    #[cfg(target_os = "linux")]
    epfd: i32,
    conns: Mutex<HashMap<i32, ParkedConn>>,
}

impl IdleReactor {
    pub(super) fn new() -> Option<Self> {
        #[cfg(target_os = "linux")]
        {
            let epfd = call_extern_c_i64("epoll_create1", &[EPOLL_CLOEXEC]).ok()? as i32;
            if epfd < 0 { return None; }
            Some(Self { epfd, conns: Mutex::new(HashMap::with_capacity(64)) })
        }
        #[cfg(not(target_os = "linux"))]
        Some(Self { conns: Mutex::new(HashMap::with_capacity(64)) })
    }

    #[cfg(target_os = "linux")]
    pub(super) fn park(&self, stream: TcpStream) -> Result<(), TcpStream> {
        use std::os::unix::io::AsRawFd;
        if stream.set_nonblocking(true).is_err() { return Err(stream); }
        let fd = stream.as_raw_fd();
        let mut g = self.conns.lock().unwrap_or_else(|e| e.into_inner());
        let is_new = !g.contains_key(&fd);
        let mut ev = EpollEvent { events: EPOLLIN_SHOT, data: fd as u64 };
        let ev_ptr = std::ptr::addr_of_mut!(ev) as u64;
        let op = if is_new { EPOLL_CTL_ADD } else { EPOLL_CTL_MOD };
        let rc = call_extern_c_i64("epoll_ctl", &[self.epfd as u64, op, fd as u64, ev_ptr]).map_or(-1, |v| v as i32);
        let ok = rc >= 0 || (!is_new && call_extern_c_i64("epoll_ctl", &[self.epfd as u64, EPOLL_CTL_ADD, fd as u64, ev_ptr]).map_or(-1, |v| v as i32) >= 0);
        if ok {
            g.insert(fd, ParkedConn { stream, parked_at: Instant::now() });
            Ok(())
        } else {
            let _ = stream.set_nonblocking(false);
            Err(stream)
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn park(&self, stream: TcpStream) -> Result<(), TcpStream> {
        if stream.set_nonblocking(true).is_err() { return Err(stream); }
        #[cfg(unix)]
        let fd = {
            use std::os::unix::io::AsRawFd;
            stream.as_raw_fd()
        };
        #[cfg(windows)]
        let fd = {
            use std::os::windows::io::AsRawSocket;
            stream.as_raw_socket() as i32
        };
        self.conns.lock().unwrap_or_else(|e| e.into_inner()).insert(fd, ParkedConn { stream, parked_at: Instant::now() });
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(super) fn poll_ready(&self, timeout_ms: i32) -> Vec<TcpStream> {
        let mut events = [EpollEvent::default(); 32];
        let n = call_extern_c_i64(
            "epoll_wait",
            &[self.epfd as u64, events.as_mut_ptr() as u64, 32, timeout_ms as i64 as u64],
        ).map_or(-1, |v| v as i32);
        let mut ready = Vec::new();
        let now = Instant::now();
        let mut g = self.conns.lock().unwrap_or_else(|e| e.into_inner());
        if n > 0 {
            for ev in &events[..(n as usize).min(32)] {
                let fd = ev.data as i32;
                let _ = call_extern_c_i64("epoll_ctl", &[self.epfd as u64, EPOLL_CTL_DEL, fd as u64, 0]);
                if let Some(p) = g.remove(&fd) {
                    let _ = p.stream.set_nonblocking(false);
                    ready.push(p.stream);
                }
            }
        }
        let expired: Vec<i32> = g.iter()
            .filter(|(_, p)| now.duration_since(p.parked_at) > Duration::from_secs(30))
            .map(|(fd, _)| *fd).collect();
        for fd in expired {
            let _ = call_extern_c_i64("epoll_ctl", &[self.epfd as u64, EPOLL_CTL_DEL, fd as u64, 0]);
            g.remove(&fd);
        }
        ready
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn poll_ready(&self, timeout_ms: i32) -> Vec<TcpStream> {
        std::thread::sleep(Duration::from_millis(timeout_ms.max(1) as u64));
        let mut g = self.conns.lock().unwrap_or_else(|e| e.into_inner());
        let mut buf = [0u8; 1];
        let mut ready_fds = Vec::new();
        let now = Instant::now();
        let mut expired = Vec::new();
        for (&fd, p) in g.iter() {
            if now.duration_since(p.parked_at) > Duration::from_secs(30) {
                expired.push(fd);
            } else if !matches!(p.stream.peek(&mut buf), Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock) {
                ready_fds.push(fd);
            }
        }
        for fd in expired { g.remove(&fd); }
        ready_fds.into_iter().filter_map(|fd| {
            let p = g.remove(&fd)?;
            let _ = p.stream.set_nonblocking(false);
            Some(p.stream)
        }).collect()
    }

    pub(super) fn clear(&self) {
        self.conns.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

#[cfg(target_os = "linux")]
impl Drop for IdleReactor {
    fn drop(&mut self) {
        let _ = call_extern_c_i64("close", &[self.epfd as u64]);
    }
}

pub(super) fn run_reactor_loop(
    reactor: Arc<IdleReactor>,
    closed: Arc<AtomicBool>,
    queue: Arc<(Mutex<VecDeque<TcpStream>>, Condvar)>,
) {
    while !closed.load(Ordering::Acquire) {
        for s in reactor.poll_ready(10) {
            let mut g = queue.0.lock().unwrap_or_else(|e| e.into_inner());
            g.push_back(s);
            queue.1.notify_one();
        }
    }
    reactor.clear();
}
