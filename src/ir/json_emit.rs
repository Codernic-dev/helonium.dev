// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::escape_json_string;
use crate::rt::RtOp;
use crate::sema::{FieldInfo, StructId, Ty, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrBinOp, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn concat_str_pairs(
        &mut self,
        a: (VReg, VReg),
        b: (VReg, VReg),
    ) -> (VReg, VReg) {
        let flat = vec![a.0, a.1, b.0, b.1];
        if let IrVal::AggPtr(tmp) =
            self.emit_rt_call_for_ty(RtOp::StrConcat as u32, flat, TypeId::STR)
        {
            let p = self.new_vreg();
            let l = self.new_vreg();
            self.emit(Inst::Load64 {
                dst: p,
                addr: tmp,
                offset: 0,
            });
            self.emit(Inst::Load64 {
                dst: l,
                addr: tmp,
                offset: 8,
            });
            (p, l)
        } else {
            a
        }
    }

    fn serialize_primitive_field(&mut self, ty: &Ty, byte_off: i32, base_addr: VReg) -> (VReg, VReg) {
        let v = self.new_vreg();
        self.emit(Inst::Load64 {
            dst: v,
            addr: base_addr,
            offset: byte_off,
        });
        let op = match ty {
            Ty::I64 => RtOp::IntToStr as u32,
            Ty::Bool => RtOp::BoolToStr as u32,
            Ty::F64 => RtOp::FloatToStr as u32,
            _ => return self.emit_const_str_pair("null"),
        };
        if let IrVal::AggPtr(tmp) = self.emit_rt_call_for_ty(op, vec![v], TypeId::STR) {
            let p = self.new_vreg();
            let l = self.new_vreg();
            self.emit(Inst::Load64 { dst: p, addr: tmp, offset: 0 });
            self.emit(Inst::Load64 { dst: l, addr: tmp, offset: 8 });
            (p, l)
        } else {
            self.emit_const_str_pair("0")
        }
    }

    fn serialize_str_field(&mut self, byte_off: i32, base_addr: VReg) -> (VReg, VReg) {
        let sp = self.new_vreg();
        let sl = self.new_vreg();
        self.emit(Inst::Load64 {
            dst: sp,
            addr: base_addr,
            offset: byte_off,
        });
        self.emit(Inst::Load64 {
            dst: sl,
            addr: base_addr,
            offset: byte_off + 8,
        });
        let esc = if let IrVal::AggPtr(tmp) =
            self.emit_rt_call_for_ty(RtOp::JsonEscapeStr as u32, vec![sp, sl], TypeId::STR)
        {
            let p = self.new_vreg();
            let l = self.new_vreg();
            self.emit(Inst::Load64 { dst: p, addr: tmp, offset: 0 });
            self.emit(Inst::Load64 { dst: l, addr: tmp, offset: 8 });
            (p, l)
        } else {
            (sp, sl)
        };
        let q1 = self.emit_const_str_pair("\"");
        let q2 = self.emit_const_str_pair("\"");
        let with_q1 = self.concat_str_pairs(q1, esc);
        self.concat_str_pairs(with_q1, q2)
    }

    fn serialize_field_val(&mut self, f: &FieldInfo, base_addr: VReg) -> (VReg, VReg) {
        let byte_off = (f.slot_offset * 8) as i32;
        match *self.g.env.ty(f.ty) {
            Ty::I64 | Ty::Bool | Ty::F64 => self.serialize_primitive_field(self.g.env.ty(f.ty), byte_off, base_addr),
            Ty::Str => self.serialize_str_field(byte_off, base_addr),
            Ty::Struct(inner_sid) => {
                let inner_addr = if byte_off == 0 {
                    base_addr
                } else {
                    let off_r = self.new_vreg();
                    self.emit(Inst::ConstInt {
                        dst: off_r,
                        val: byte_off as i64,
                    });
                    let shifted = self.new_vreg();
                    self.emit(Inst::BinOp {
                        op: IrBinOp::Add,
                        dst: shifted,
                        lhs: base_addr,
                        rhs: off_r,
                    });
                    shifted
                };
                self.serialize_struct_to_json(inner_sid, inner_addr)
            }
            _ => self.emit_const_str_pair("null"),
        }
    }

    pub(super) fn serialize_struct_to_json(
        &mut self,
        sid: StructId,
        base_addr: VReg,
    ) -> (VReg, VReg) {
        let fields = self.g.env.structs[sid.0 as usize].fields.clone();
        if fields.is_empty() {
            return self.emit_const_str_pair("{}");
        }
        let mut acc: Option<(VReg, VReg)> = None;
        for (idx, f) in fields.iter().enumerate() {
            let fname = escape_json_string(self.g.interner.resolve(f.name));
            let prefix = if idx == 0 {
                format!("{{\"{}\":", fname)
            } else {
                format!(",\"{}\":", fname)
            };
            let pref_pair = self.emit_const_str_pair(&prefix);
            acc = match acc {
                None => Some(pref_pair),
                Some(prev) => Some(self.concat_str_pairs(prev, pref_pair)),
            };
            let val_pair = self.serialize_field_val(f, base_addr);
            acc = match acc {
                None => Some(val_pair),
                Some(prev) => Some(self.concat_str_pairs(prev, val_pair)),
            };
        }
        let close_brace = self.emit_const_str_pair("}");
        match acc {
            Some(a) => self.concat_str_pairs(a, close_brace),
            None => close_brace,
        }
    }
}
