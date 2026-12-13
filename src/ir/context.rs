// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};
use crate::ast::{Ast, FnDecl};
use crate::intern::{Interner, Sym};
use crate::sema::{CheckedFn, ClosureDef, GlobalEnv, LocalId, Ty, TypeId};
use super::types::{Inst, LabelId, VReg};

#[inline]
pub(super) fn is_agg(env: &GlobalEnv, ty: TypeId) -> bool {
    matches!(
        env.ty(ty),
        Ty::Struct(_)
        | Ty::Enum(_)
        | Ty::Option(_)
        | Ty::Result { .. }
        | Ty::Str
        | Ty::Slice { .. }
        | Ty::HttpResp
        | Ty::DynPort { .. }
        | Ty::Fn { .. }
        | Ty::ClosureAny
    )
}

pub(super) struct ActiveIrClosure {
    pub(super) env_vreg: VReg,
    pub(super) capture_map: HashMap<LocalId, (u32, bool)>,
}

pub(super) struct GlobalContext<'a> {
    pub(super) fdecl: &'a FnDecl,
    pub(super) ast: &'a Ast,
    pub(super) env: &'a GlobalEnv,
    pub(super) interner: &'a Interner,
    pub(super) cf: &'a CheckedFn,
    pub(super) closure_defs: &'a [ClosureDef],
    pub(super) closure_func_base: u32,
    pub(super) active_closure: Option<ActiveIrClosure>,
}

pub(super) struct StringTable<'a> {
    pub(super) strings: &'a mut Vec<Vec<u8>>,
    pub(super) str_map: &'a mut HashMap<Sym, u32>,
}

pub(super) struct FnLowerState {
    pub(super) next_vreg: u32,
    pub(super) next_lbl: u32,
    pub(super) stack_bytes: u32,
    pub(super) local_offsets: Vec<u32>,
    pub(super) sret_vreg: Option<VReg>,
    pub(super) ret_ty: TypeId,
    pub(super) loop_stack: Vec<(LabelId, LabelId, usize)>,
    pub(super) scope_drops: Vec<Vec<(LocalId, TypeId)>>,
    pub(super) stmt_temps: Vec<(VReg, TypeId)>,
    pub(super) escaped_syms: HashSet<Sym>,
    pub(super) insts: Vec<Inst>,
}

pub(super) struct FnLower<'a> {
    pub(super) g: GlobalContext<'a>,
    pub(super) s: StringTable<'a>,
    pub(super) state: FnLowerState,
}

impl<'a> FnLower<'a> {
    #[inline]
    pub(super) fn new_vreg(&mut self) -> VReg {
        let r = VReg(self.state.next_vreg);
        self.state.next_vreg += 1;
        r
    }

    #[inline]
    pub(super) fn new_label(&mut self) -> LabelId {
        let l = LabelId(self.state.next_lbl);
        self.state.next_lbl += 1;
        l
    }

    #[inline]
    pub(super) fn alloc_temp_slots(&mut self, slots: u32) -> VReg {
        let off = self.state.stack_bytes;
        self.state.stack_bytes += slots.max(1) * 8;
        let addr = self.new_vreg();
        self.emit(Inst::StackAddr {
            dst: addr,
            byte_offset: off,
        });
        addr
    }

    #[inline]
    pub(super) fn emit(&mut self, inst: Inst) {
        self.state.insts.push(inst);
    }

    pub(super) fn intern_str_bytes(&mut self, sym: Sym) -> (u32, usize) {
        let s = self.g.interner.resolve(sym);
        let byte_len = s.len();
        if let Some(&id) = self.s.str_map.get(&sym) {
            return (id, byte_len);
        }
        let id = self.s.strings.len() as u32;
        self.s.strings.push(s.as_bytes().to_vec());
        self.s.str_map.insert(sym, id);
        (id, byte_len)
    }

    pub(super) fn intern_raw_str(&mut self, s: &str) -> (u32, usize) {
        let bytes = s.as_bytes();
        if let Some(pos) = self.s.strings.iter().position(|b| b.as_slice() == bytes) {
            return (pos as u32, bytes.len());
        }
        let id = self.s.strings.len() as u32;
        self.s.strings.push(bytes.to_vec());
        (id, bytes.len())
    }

    pub(super) fn emit_const_str_pair(&mut self, s: &str) -> (VReg, VReg) {
        let (str_id, byte_len) = self.intern_raw_str(s);
        let p_reg = self.new_vreg();
        let l_reg = self.new_vreg();
        self.emit(Inst::ConstStrPtr {
            dst: p_reg,
            str_id,
        });
        self.emit(Inst::ConstInt {
            dst: l_reg,
            val: byte_len as i64,
        });
        (p_reg, l_reg)
    }

    pub(super) fn copy_slots(
        &mut self,
        dst_addr: VReg,
        dst_base_off: i32,
        src_addr: VReg,
        src_base_off: i32,
        slots: u32,
    ) {
        let tmp = self.new_vreg();
        for s in 0..slots {
            let delta = (s * 8) as i32;
            self.emit(Inst::Load64 {
                dst: tmp,
                addr: src_addr,
                offset: src_base_off + delta,
            });
            self.emit(Inst::Store64 {
                src: tmp,
                addr: dst_addr,
                offset: dst_base_off + delta,
            });
        }
    }
}
