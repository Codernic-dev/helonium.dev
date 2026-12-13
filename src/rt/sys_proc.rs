// SPDX-License-Identifier: Apache-2.0

use std::io::Write;
use std::process::{Command, Output, Stdio};

use crate::rt::containers::vec_slab::read_vec_strs;
use crate::rt::ffi::{read_arg, slice_to_str};
use crate::rt::json::{alloc_json, JsonVal};
use crate::rt::RtOp;

fn spawn_with_io(cmd: &mut Command, stdin_data: Option<&str>) -> std::io::Result<Output> {
    let Some(input) = stdin_data else {
        return cmd.output();
    };
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(input.as_bytes());
    }
    child.wait_with_output()
}

fn run_command(prog: &str, args: &[String], cwd: Option<&str>, stdin_data: Option<&str>) -> (bool, i64, String, String) {
    if prog.is_empty() {
        return (false, -1, String::new(), "empty program name".to_string());
    }
    let mut cmd = Command::new(prog);
    cmd.args(args);
    if let Some(dir) = cwd {
        if !dir.is_empty() {
            cmd.current_dir(dir);
        }
    }
    match spawn_with_io(&mut cmd, stdin_data) {
        Ok(out) => (
            out.status.success(),
            out.status.code().map(i64::from).unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ),
        Err(err) => (false, -1, String::new(), err.to_string()),
    }
}

fn pack_exec_json(ok: bool, code: i64, stdout: String, stderr: String) -> u64 {
    alloc_json(JsonVal::Object(vec![
        ("ok".to_string(), JsonVal::Bool(ok)),
        ("exit_code".to_string(), JsonVal::Int(code)),
        ("stdout".to_string(), JsonVal::Str(stdout)),
        ("stderr".to_string(), JsonVal::Str(stderr)),
    ]))
}

pub fn dispatch(op: u64, args_ptr: usize, _rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let prog = slice_to_str(a(0), a(1));
    let args = read_vec_strs(a(2));
    match op {
        x if x == RtOp::SysExec as u64 => {
            let (ok, code, out, err) = run_command(prog, &args, None, None);
            pack_exec_json(ok, code, out, err)
        }
        x if x == RtOp::SysExecIn as u64 => {
            let cwd = slice_to_str(a(3), a(4));
            let (ok, code, out, err) = run_command(prog, &args, Some(cwd), None);
            pack_exec_json(ok, code, out, err)
        }
        x if x == RtOp::SysExecStdin as u64 => {
            let cwd = slice_to_str(a(3), a(4));
            let stdin_data = slice_to_str(a(5), a(6));
            let (ok, code, out, err) = run_command(prog, &args, Some(cwd), Some(stdin_data));
            pack_exec_json(ok, code, out, err)
        }
        x if x == RtOp::SysExecStatus as u64 => {
            run_command(prog, &args, None, None).1 as u64
        }
        _ => 0,
    }
}
