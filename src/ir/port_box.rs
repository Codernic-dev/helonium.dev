// SPDX-License-Identifier: Apache-2.0

use crate::rt::RtOp;
use crate::sema::{PortId, Ty, TypeId};

use super::context::FnLower;
use super::types::{Inst, IrBinOp, IrVal, LabelId, VReg};

impl<'a> FnLower<'a> {
    /// Heap-boxes any `DynPort` adapter pointers stored inside a `service` (or directly in a `DynPort`)
    /// before moving the value into a thread-safe `Shared`/`Mutex`/`RwLock` cell.
    pub(super) fn box_service_dyn_ports(&mut self, val: IrVal, ty: TypeId) -> IrVal {
        let base_ptr = match val {
            IrVal::AggPtr(p) => p,
            other => return other,
        };
        match self.g.env.ty(ty).clone() {
            Ty::DynPort { port_id, .. } => self.box_one_dyn_port(base_ptr, port_id),
            Ty::Struct(sid) if self.g.env.structs[sid.0 as usize].is_service => {
                let fields: Vec<(u32, TypeId)> = self.g.env.structs[sid.0 as usize]
                    .fields
                    .iter()
                    .map(|f| (f.slot_offset, f.ty))
                    .collect();
                for (slot_off, fty) in fields {
                    if let Ty::DynPort { port_id, .. } = *self.g.env.ty(fty) {
                        let ptr = self.addr_with_offset(base_ptr, (slot_off as i32) * 8);
                        self.box_one_dyn_port(ptr, port_id);
                    }
                }
            }
            _ => {}
        }
        IrVal::AggPtr(base_ptr)
    }

    fn addr_with_offset(&mut self, base: VReg, byte_off: i32) -> VReg {
        if byte_off == 0 {
            return base;
        }
        let off_r = self.new_vreg();
        let out = self.new_vreg();
        self.emit(Inst::ConstInt { dst: off_r, val: i64::from(byte_off) });
        self.emit(Inst::BinOp { op: IrBinOp::Add, dst: out, lhs: base, rhs: off_r });
        out
    }

    fn box_one_dyn_port(&mut self, port_ptr: VReg, port_id: PortId) {
        let orig_ptr = self.new_vreg();
        let tag_reg = self.new_vreg();
        let boxed_ptr = self.new_vreg();
        self.emit(Inst::Load64 { dst: orig_ptr, addr: port_ptr, offset: 0 });
        self.emit(Inst::Load64 { dst: tag_reg, addr: port_ptr, offset: 8 });
        self.emit(Inst::Mov { dst: boxed_ptr, src: orig_ptr });
        let impls: Vec<(u32, u32)> = self.g.env.ports[port_id.0 as usize]
            .impls
            .iter()
            .map(|imp| (imp.impl_tag, self.g.env.structs[imp.struct_id.0 as usize].total_slots))
            .collect();
        let done_lbl = self.new_label();
        for (impl_tag, slots) in impls {
            if slots > 0 {
                self.emit_tag_clone_branch(orig_ptr, tag_reg, boxed_ptr, impl_tag, slots, done_lbl);
            }
        }
        self.emit(Inst::Label(done_lbl));
        self.emit(Inst::Store64 { src: boxed_ptr, addr: port_ptr, offset: 0 });
    }

    fn emit_tag_clone_branch(
        &mut self,
        orig_ptr: VReg,
        tag_reg: VReg,
        boxed_ptr: VReg,
        impl_tag: u32,
        slots: u32,
        done_lbl: LabelId,
    ) {
        let tag_const = self.new_vreg();
        let eq_reg = self.new_vreg();
        let slots_reg = self.new_vreg();
        let hit_lbl = self.new_label();
        let next_lbl = self.new_label();
        self.emit(Inst::ConstInt { dst: tag_const, val: i64::from(impl_tag) });
        self.emit(Inst::BinOp { op: IrBinOp::Eq, dst: eq_reg, lhs: tag_reg, rhs: tag_const });
        self.emit(Inst::Branch { cond: eq_reg, then_lbl: hit_lbl, else_lbl: next_lbl });
        self.emit(Inst::Label(hit_lbl));
        self.emit(Inst::ConstInt { dst: slots_reg, val: i64::from(slots) });
        let cloned = self.new_vreg();
        self.emit(Inst::RtCall {
            op: RtOp::HeapClonePtr as u32,
            args: vec![orig_ptr, slots_reg],
            ret_slots: 1,
            dst: Some(cloned),
        });
        self.emit(Inst::Mov { dst: boxed_ptr, src: cloned });
        self.emit(Inst::Jump(done_lbl));
        self.emit(Inst::Label(next_lbl));
    }
}
