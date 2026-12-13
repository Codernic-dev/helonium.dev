// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

thread_local! {
    static TL_PARAMS: RefCell<HashMap<usize, HashMap<String, String>>> = RefCell::new(HashMap::new());
}

use crate::rt::alloc_rt_str;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};

pub struct RouteEntry {
    pub method: String,
    pub pattern: String,
    pub handler_id: i64,
}

pub struct RouterInstance {
    pub routes: Vec<RouteEntry>,
    pub params: HashMap<String, String>,
}

static ROUTERS: OnceLock<Mutex<Vec<Option<RouterInstance>>>> = OnceLock::new();

fn routers() -> &'static Mutex<Vec<Option<RouterInstance>>> {
    ROUTERS.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        v.push(None);
        Mutex::new(v)
    })
}

fn match_path(pattern: &str, path: &str) -> Option<HashMap<String, String>> {
    let pat_segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let path_segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let mut params = HashMap::new();

    let mut i = 0;
    while i < pat_segs.len() {
        let pat = pat_segs[i];
        if let Some(wildcard_name) = pat.strip_prefix('*') {
            let rest: Vec<&str> = path_segs.iter().skip(i).copied().collect();
            params.insert(wildcard_name.to_string(), rest.join("/"));
            return Some(params);
        }
        if i >= path_segs.len() {
            return None;
        }
        let seg = path_segs[i];
        if let Some(param_name) = pat.strip_prefix(':') {
            params.insert(param_name.to_string(), seg.to_string());
        } else if pat != seg {
            return None;
        }
        i += 1;
    }

    if i == path_segs.len() {
        Some(params)
    } else {
        None
    }
}

pub fn dispatch_router_new() -> u64 {
    let mut g = routers().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as i64;
    g.push(Some(RouterInstance {
        routes: Vec::new(),
        params: HashMap::new(),
    }));
    id as u64
}

pub fn dispatch_router_add(args_ptr: usize) -> u64 {
    let r_id = read_arg(args_ptr, 0) as usize;
    let method = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    let pattern = slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4));
    let handler_id = read_arg(args_ptr, 5) as i64;

    let mut g = routers().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(router)) = g.get_mut(r_id) {
        router.routes.push(RouteEntry {
            method: method.to_string(),
            pattern: pattern.to_string(),
            handler_id,
        });
        1u64
    } else {
        0u64
    }
}

pub fn dispatch_router_match(args_ptr: usize) -> u64 {
    let r_id = read_arg(args_ptr, 0) as usize;
    let method = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    let path = slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4));
    let clean_path = path.split('?').next().unwrap_or(path);

    let (matched, matched_params) = {
        let mut g = routers().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Some(router)) = g.get_mut(r_id) {
            router.params.clear();
            let mut matched = -1i64;
            for entry in &router.routes {
                if entry.method.eq_ignore_ascii_case(method) {
                    if let Some(params) = match_path(&entry.pattern, clean_path) {
                        router.params = params;
                        matched = entry.handler_id;
                        break;
                    }
                }
            }
            (matched, router.params.clone())
        } else {
            (-1i64, HashMap::new())
        }
    };
    TL_PARAMS.with(|m| { m.borrow_mut().insert(r_id, matched_params); });
    matched as u64
}

pub fn dispatch_router_param(args_ptr: usize, rets_ptr: usize) -> u64 {
    let r_id = read_arg(args_ptr, 0) as usize;
    let name = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));

    let tl_val = TL_PARAMS.with(|m| m.borrow().get(&r_id).and_then(|p| p.get(name).cloned()));
    let val = tl_val.unwrap_or_else(|| {
        let g = routers().lock().unwrap_or_else(|e| e.into_inner());
        g.get(r_id).and_then(|opt| opt.as_ref()).and_then(|r| r.params.get(name).cloned()).unwrap_or_default()
    });
    let (p, l) = alloc_rt_str(val);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}
