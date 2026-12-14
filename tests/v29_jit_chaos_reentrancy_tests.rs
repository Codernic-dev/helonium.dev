// SPDX-License-Identifier: Apache-2.0

use std::sync::{Arc, Barrier};
use std::time::Duration;

use helonium::check_source_verified;
use helonium::codegen::jit::{active_host_execs, emit_verified_hosted_blob, execute_verified_hosted_module, map_verified_module};
use helonium::codegen::Target;
use helonium::rt::plugin_sandbox::{record_trap, PluginTrap, SandboxGuard};
use helonium::rt::store::ephemeral_arena_counts;

#[test]
fn sustained_multithread_jit_load_reclaims_epochs_without_idle_stop() {
    let alloc_src = concat!(
        "fn main() -> i64 {\n",
        "    let s = \"alpha_\" + to_str(42) + \"_omega\";\n",
        "    let mut v = Vec::<i64>::new(); v.push(1); v.push(2); v.push(s.len());\n",
        "    let b = Bytes::from_str(s);\n",
        "    if v.len() == 3 && b.len() > 0 { 0 } else { 1 }\n",
        "}\n",
    );
    let slow_src = "#[capabilities(time)]\nfn main() -> i64 { async::sleep_ms(220); 0 }\n";
    let (_, alloc_ir) = check_source_verified(alloc_src).expect("check alloc");
    let (_, slow_ir) = check_source_verified(slow_src).expect("check slow");
    let alloc_blob = Arc::new(emit_verified_hosted_blob(&alloc_ir, Target::host()).expect("alloc blob"));
    let slow_blob = Arc::new(emit_verified_hosted_blob(&slow_ir, Target::host()).expect("slow blob"));

    let start_bar = Arc::new(Barrier::new(9));
    let (sa0, vs0, st0) = ephemeral_arena_counts();
    std::thread::scope(|s| {
        let slow_b = Arc::clone(&slow_blob);
        let sb = Arc::clone(&start_bar);
        s.spawn(move || { sb.wait(); assert_eq!(execute_verified_hosted_module(&slow_b), Ok(0)); });
        for _ in 0..8 {
            let ab = Arc::clone(&alloc_blob);
            let sb = Arc::clone(&start_bar);
            s.spawn(move || {
                sb.wait();
                for _ in 0..150 { assert_eq!(execute_verified_hosted_module(&ab), Ok(0)); }
            });
        }
    });
    let (sa1, vs1, st1) = ephemeral_arena_counts();
    assert_eq!(active_host_execs(), 0);
    assert!(sa1 <= sa0 + 64 && vs1 <= vs0 + 64 && st1 <= st0 + 64, "unbounded arena growth: ({sa0},{vs0},{st0}) -> ({sa1},{vs1},{st1})");
}

#[test]
fn concurrent_mapped_module_drops_and_trapped_exits_stay_isolated() {
    let src = "fn main() -> i64 { let x = 21 + 21; assert_eq(x, 42); 0 }\n";
    let (_, ir) = check_source_verified(src).expect("check ok");
    let blob = Arc::new(emit_verified_hosted_blob(&ir, Target::host()).expect("blob"));
    std::thread::scope(|s| {
        for tid in 0..8 {
            let b = Arc::clone(&blob);
            s.spawn(move || {
                for _ in 0..40 {
                    let m = Arc::new(map_verified_module(&b).expect("map"));
                    let g = SandboxGuard::enter(0, 100_000, 1024 * 1024, "t".into(), tid, 0, 0);
                    let code = if tid % 2 == 0 {
                        record_trap(PluginTrap::GuestExit(7));
                        g.finish();
                        i32::MIN
                    } else {
                        let r = m.execute();
                        let out = g.finish();
                        assert!(out.trapped.is_none());
                        r
                    };
                    if tid % 2 != 0 { assert_eq!(code, 0); } else { assert_eq!(code, i32::MIN); }
                    drop(m);
                }
                std::thread::sleep(Duration::from_millis(1));
            });
        }
    });
}
