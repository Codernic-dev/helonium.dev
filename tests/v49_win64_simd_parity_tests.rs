// SPDX-License-Identifier: Apache-2.0

use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::codegen::{emit_executable_with_opts, Target};
use helonium::ir::{
    FuncId, Inst, IrBinOp, IrFloatOp, IrFunc, IrModule, IrParamKind, LabelId, ScalarKind, VReg,
};

fn has_avx2() -> bool {
    cfg!(target_arch = "x86_64") && std::arch::is_x86_feature_detected!("avx2")
}

fn assert_win64_xmm_save_restore(bytes: &[u8], count: u8) {
    let sub_rsp = [0x48, 0x83, 0xec, count * 16];
    let add_rsp = [0x48, 0x83, 0xc4, count * 16];
    assert!(bytes.windows(4).any(|w| w == sub_rsp), "missing sub rsp, {}", count * 16);
    assert!(bytes.windows(4).any(|w| w == add_rsp), "missing add rsp, {}", count * 16);
    for i in 0..count {
        let xmm = 6 + i;
        let disp = i * 16;
        let modrm = 0x44 | ((xmm & 7) << 3);
        let (st, ld): (Vec<u8>, Vec<u8>) = if xmm < 8 {
            (vec![0xc5, 0xfa, 0x7f, modrm, 0x24, disp], vec![0xc5, 0xfa, 0x6f, modrm, 0x24, disp])
        } else {
            (
                vec![0xc4, 0x61, 0x7a, 0x7f, modrm, 0x24, disp],
                vec![0xc4, 0x61, 0x7a, 0x6f, modrm, 0x24, disp],
            )
        };
        assert!(bytes.windows(st.len()).any(|w| w == st.as_slice()), "missing save xmm{xmm}");
        assert!(bytes.windows(ld.len()).any(|w| w == ld.as_slice()), "missing restore xmm{xmm}");
    }
    assert!(bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "missing vzeroupper");
}

fn make_dot_mod(is_fp: bool, spill_ptrs: bool) -> IrModule {
    let kind = if is_fp { ScalarKind::F64 } else { ScalarKind::I64 };
    let (param_count, start, limit, p1, p2) = if spill_ptrs {
        (6, VReg(2), VReg(3), VReg(9), VReg(10))
    } else {
        (4, VReg(2), VReg(3), VReg(0), VReg(1))
    };
    let (iv, acc, c1, cmp, ea, eb, prod) = (VReg(6), VReg(7), VReg(8), VReg(11), VReg(12), VReg(13), VReg(14));
    let mut insts = vec![
        Inst::Mov { dst: iv, src: start },
        Inst::ConstInt { dst: acc, val: 0 },
        Inst::ConstInt { dst: c1, val: 1 },
    ];
    if spill_ptrs {
        insts.push(Inst::StackAddr { dst: p1, byte_offset: 0 });
        insts.push(Inst::StackAddr { dst: p2, byte_offset: 256 });
    }
    insts.extend([
        Inst::Jump(LabelId(0)),
        Inst::Label(LabelId(0)),
        Inst::BinOp { op: IrBinOp::Lt, dst: cmp, lhs: iv, rhs: limit },
        Inst::Branch { cond: cmp, then_lbl: LabelId(1), else_lbl: LabelId(2) },
        Inst::Label(LabelId(1)),
        Inst::LoadElem { dst: ea, ptr: p1, idx: iv, kind },
        Inst::LoadElem { dst: eb, ptr: p2, idx: iv, kind },
    ]);
    if is_fp {
        insts.push(Inst::FloatBinOp { op: IrFloatOp::Mul, dst: prod, lhs: ea, rhs: eb });
        insts.push(Inst::FloatBinOp { op: IrFloatOp::Add, dst: acc, lhs: acc, rhs: prod });
    } else {
        insts.push(Inst::BinOp { op: IrBinOp::Mul, dst: prod, lhs: ea, rhs: eb });
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: acc, lhs: acc, rhs: prod });
    }
    insts.extend([Inst::BinOp { op: IrBinOp::Add, dst: iv, lhs: iv, rhs: c1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(2))]);
    if spill_ptrs {
        let rv = VReg(15);
        insts.push(Inst::BinOp { op: IrBinOp::Add, dst: rv, lhs: acc, rhs: VReg(0) });
        for r in [VReg(1), VReg(4), VReg(5), p1, p2] {
            insts.push(Inst::BinOp { op: IrBinOp::Add, dst: rv, lhs: rv, rhs: r });
        }
        insts.push(Inst::Ret { val: Some(rv) });
    } else {
        insts.push(Inst::Ret { val: Some(acc) });
    }
    let f = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count,
        param_kinds: vec![IrParamKind::I64; param_count as usize],
        vreg_count: 16, label_count: 3, local_stack_bytes: if spill_ptrs { 512 } else { 0 },
        src_file: "v49.hl".into(), src_line: 1, insts,
    };
    IrModule { funcs: vec![f], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn make_xor_mod(red_op: IrBinOp) -> IrModule {
    let f = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 3,
        param_kinds: vec![IrParamKind::I64; 3], vreg_count: 8, label_count: 3,
        local_stack_bytes: 0, src_file: "v49x.hl".into(), src_line: 1,
        insts: vec![
            Inst::Mov { dst: VReg(3), src: VReg(0) }, Inst::ConstInt { dst: VReg(4), val: 0 },
            Inst::ConstInt { dst: VReg(5), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(1) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
            Inst::BinOp { op: IrBinOp::BitXor, dst: VReg(7), lhs: VReg(3), rhs: VReg(2) },
            Inst::BinOp { op: red_op, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(4)) },
        ],
    };
    IrModule { funcs: vec![f], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

fn make_f64_sum_mod() -> IrModule {
    let f = IrFunc {
        id: FuncId(0), name: "main".into(), is_main: true, param_count: 3,
        param_kinds: vec![IrParamKind::I64; 3], vreg_count: 8, label_count: 3,
        local_stack_bytes: 0, src_file: "v49s.hl".into(), src_line: 1,
        insts: vec![
            Inst::Mov { dst: VReg(3), src: VReg(1) }, Inst::ConstInt { dst: VReg(4), val: 0 },
            Inst::ConstInt { dst: VReg(5), val: 1 }, Inst::Jump(LabelId(0)), Inst::Label(LabelId(0)),
            Inst::BinOp { op: IrBinOp::Lt, dst: VReg(6), lhs: VReg(3), rhs: VReg(2) },
            Inst::Branch { cond: VReg(6), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
            Inst::LoadElem { dst: VReg(7), ptr: VReg(0), idx: VReg(3), kind: ScalarKind::F64 },
            Inst::FloatBinOp { op: IrFloatOp::Add, dst: VReg(4), lhs: VReg(4), rhs: VReg(7) },
            Inst::BinOp { op: IrBinOp::Add, dst: VReg(3), lhs: VReg(3), rhs: VReg(5) },
            Inst::Jump(LabelId(0)), Inst::Label(LabelId(2)), Inst::Ret { val: Some(VReg(4)) },
        ],
    };
    IrModule { funcs: vec![f], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
}

#[test]
fn win64_dot_i64_and_7gpr_spill_emit_xmm6_9_save_restore() {
    for spill in [false, true] {
        let ir = make_dot_mod(false, spill);
        let bytes = compile_x64(&ir, OsAbi::Windows);
        if has_avx2() {
            assert!(bytes.windows(4).any(|w| w == [0x48, 0x83, 0xec, 0x40]), "missing sub rsp, 64 (spill={spill})");
            assert_win64_xmm_save_restore(&bytes, 4);
            assert!(
                bytes.windows(4).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 1 && w[3] == 0xf4),
                "Win64 dot_i64 missing vpmuludq (spill={spill})"
            );
        }
        let pe = emit_executable_with_opts(&ir, Target::WindowsX64, false).expect("PE dot_i64");
        assert!(pe.starts_with(b"MZ"));
    }
}

#[test]
fn win64_xor_reduce_emits_xmm6_11_save_restore() {
    for op in [IrBinOp::BitXor, IrBinOp::Add] {
        let ir = make_xor_mod(op);
        let bytes = compile_x64(&ir, OsAbi::Windows);
        if has_avx2() {
            assert_win64_xmm_save_restore(&bytes, 6);
            assert!(
                bytes.windows(5).any(|w| w[0] == 0xc4 && w[1] == 0x41 && w[3] == 0xef && w[4] == 0xda),
                "Win64 xor missing vpxor ymm11, ymm(4..7), ymm10"
            );
        }
        let pe = emit_executable_with_opts(&ir, Target::WindowsX64, false).expect("PE xor");
        assert!(pe.starts_with(b"MZ"));
    }
}

#[test]
fn win64_fp_dot_and_f64_sum_abi_safety() {
    for spill in [false, true] {
        let ir = make_dot_mod(true, spill);
        let bytes = compile_x64(&ir, OsAbi::Windows);
        if has_avx2() {
            assert!(bytes.windows(3).any(|w| w == [0xc5, 0xf8, 0x77]), "Win64 fp_dot missing vzeroupper (spill={spill})");
            if std::arch::is_x86_feature_detected!("fma") {
                assert!(
                    bytes.windows(4).any(|w| w[0] == 0xc4 && (w[1] & 0x1f) == 2 && (w[2] & 0x80) != 0 && w[3] == 0xb8),
                    "Win64 fp_dot missing vfmadd231pd"
                );
            }
        }
        let pe = emit_executable_with_opts(&ir, Target::WindowsX64, false).expect("PE fp_dot");
        assert!(pe.starts_with(b"MZ"));
    }
    let sum_bytes = compile_x64(&make_f64_sum_mod(), OsAbi::Windows);
    if has_avx2() {
        assert_win64_xmm_save_restore(&sum_bytes, 4);
    }
}
