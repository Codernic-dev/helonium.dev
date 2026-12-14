// SPDX-License-Identifier: Apache-2.0

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::{alloc_rt_str, create_str_vec, get_program_args, RtOp};

fn dispatch_cli_flag(args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let set_ret = |i: usize, v: u64| write_ret(rets_ptr, i, v);
    let flag = slice_to_str(a(0), a(1));
    let def = slice_to_str(a(2), a(3));
    let pargs = get_program_args();
    let eq_prefix = format!("{}=", flag);
    let mut found: Option<String> = None;
    let mut i = 0;
    while i < pargs.len() {
        if pargs[i] == flag && i + 1 < pargs.len() {
            found = Some(pargs[i + 1].clone());
            break;
        } else if let Some(rest) = pargs[i].strip_prefix(&eq_prefix) {
            found = Some(rest.to_string());
            break;
        }
        i += 1;
    }
    let (p, l) = alloc_rt_str(found.unwrap_or_else(|| def.to_string()));
    set_ret(0, p);
    set_ret(1, l);
    0
}

fn dispatch_cli(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    let set_ret = |i: usize, v: u64| write_ret(rets_ptr, i, v);
    match op {
        x if x == RtOp::CliArgCount as u64 => Some(get_program_args().len() as u64),
        x if x == RtOp::CliArg as u64 => {
            let s = get_program_args().get(a(0) as usize).cloned().unwrap_or_default();
            let (p, l) = alloc_rt_str(s);
            set_ret(0, p);
            set_ret(1, l);
            Some(0)
        }
        x if x == RtOp::CliHasFlag as u64 => {
            let flag = slice_to_str(a(0), a(1));
            Some(u64::from(get_program_args().iter().any(|item| item == flag)))
        }
        x if x == RtOp::CliFlagOr as u64 => Some(dispatch_cli_flag(args_ptr, rets_ptr)),
        x if x == RtOp::CliEnvOr as u64 => {
            let key = slice_to_str(a(0), a(1));
            let def = slice_to_str(a(2), a(3));
            let val = std::env::var(key).unwrap_or_else(|_| def.to_string());
            let (p, l) = alloc_rt_str(val);
            set_ret(0, p);
            set_ret(1, l);
            Some(0)
        }
        x if x == RtOp::CliEprintln as u64 => {
            if !crate::rt::plugin_sandbox::is_sandbox_active() {
                eprintln!("{}", slice_to_str(a(0), a(1)));
            }
            Some(0)
        }
        _ => dispatch_cli_stdin_cwd(op, rets_ptr),
    }
}

fn dispatch_cli_stdin_cwd(op: u64, rets_ptr: usize) -> Option<u64> {
    let set_ret = |i: usize, v: u64| write_ret(rets_ptr, i, v);
    match op {
        x if x == RtOp::CliReadStdin as u64 => {
            let mut buf = String::new();
            let _ = std::io::stdin().read_to_string(&mut buf);
            let (p, l) = alloc_rt_str(buf);
            set_ret(0, p);
            set_ret(1, l);
            Some(0)
        }
        x if x == RtOp::CliCwd as u64 => {
            let cwd = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (p, l) = alloc_rt_str(cwd);
            set_ret(0, p);
            set_ret(1, l);
            Some(0)
        }
        _ => None,
    }
}

fn dispatch_fs_read(args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let set_ret = |i: usize, v: u64| write_ret(rets_ptr, i, v);
    let path = slice_to_str(a(0), a(1));
    match fs::read_to_string(path) {
        Ok(content) => {
            let (p, l) = alloc_rt_str(content);
            set_ret(0, p);
            set_ret(1, l);
            1
        }
        Err(_) => {
            set_ret(0, 0);
            set_ret(1, 0);
            0
        }
    }
}

fn dispatch_fs_list(args_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let path = slice_to_str(a(0), a(1));
    let mut entries = Vec::new();
    if let Ok(rd) = fs::read_dir(path) {
        for entry in rd.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                entries.push(name.to_string());
            }
        }
    }
    entries.sort();
    create_str_vec(entries)
}

fn dispatch_fs(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::FsReadToString as u64 => dispatch_fs_read(args_ptr, rets_ptr),
        x if x == RtOp::FsWrite as u64 => {
            let ok = fs::write(slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)).as_bytes()).is_ok();
            u64::from(ok)
        }
        x if x == RtOp::FsAppend as u64 => {
            let ok = OpenOptions::new()
                .create(true).append(true).open(slice_to_str(a(0), a(1)))
                .and_then(|mut f| f.write_all(slice_to_str(a(2), a(3)).as_bytes()))
                .is_ok();
            u64::from(ok)
        }
        x if x == RtOp::FsExists as u64 => u64::from(std::path::Path::new(slice_to_str(a(0), a(1))).exists()),
        x if x == RtOp::FsRemove as u64 => {
            let p = std::path::Path::new(slice_to_str(a(0), a(1)));
            u64::from(if p.is_dir() { fs::remove_dir_all(p).is_ok() } else { fs::remove_file(p).is_ok() })
        }
        x if x == RtOp::FsMkdirAll as u64 => u64::from(fs::create_dir_all(slice_to_str(a(0), a(1))).is_ok()),
        x if x == RtOp::FsListDir as u64 => dispatch_fs_list(args_ptr),
        x if x == RtOp::FsReadBytes as u64 => {
            let data = fs::read(slice_to_str(a(0), a(1))).unwrap_or_default();
            crate::rt::bytes_store::alloc_bytes_buf(data)
        }
        x if x == RtOp::FsWriteBytes as u64 => {
            let path = slice_to_str(a(0), a(1));
            let ok = crate::rt::bytes_store::with_bytes_buf(a(2), |slice| fs::write(path, slice).is_ok())
                .unwrap_or(false);
            u64::from(ok)
        }
        _ => 0,
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(res) = dispatch_cli(op, args_ptr, rets_ptr) {
        return res;
    }
    dispatch_fs(op, args_ptr, rets_ptr)
}
