// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, Span};
use crate::intern::{Interner, Sym};
use crate::rt::json::escape_json_string;
use crate::sema::{EnumId, GlobalEnv, StructId, Ty, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrVal};

impl<'a> FnLower<'a> {
    pub(super) fn lower_struct_init(
        &mut self,
        ty: TypeId,
        fields: &[(Sym, ExprId, Span)],
    ) -> IrVal {
        let Ty::Struct(sid) = *self.g.env.ty(ty) else {
            return IrVal::Unit;
        };
        let total_slots = self.g.env.structs[sid.0 as usize].total_slots;
        let dst_ptr = self.alloc_temp_slots(total_slots);
        for (fname, fexpr, _) in fields {
            let fval = self.lower_expr(*fexpr);
            let Some(finfo) = self.g.env.structs[sid.0 as usize]
                .fields
                .iter()
                .find(|f| f.name == *fname)
            else {
                continue;
            };
            let byte_off = (finfo.slot_offset * 8) as i32;
            let fty = finfo.ty;
            match fval {
                IrVal::Scalar(v) => {
                    self.emit(Inst::Store64 {
                        src: v,
                        addr: dst_ptr,
                        offset: byte_off,
                    });
                }
                IrVal::AggPtr(src_p) => {
                    let fslots = self.g.env.size_slots(fty);
                    self.copy_slots(dst_ptr, byte_off, src_p, 0, fslots);
                }
                IrVal::Unit => {}
            }
        }
        IrVal::AggPtr(dst_ptr)
    }

    pub(super) fn lower_enum_init(&mut self, en_id: EnumId, tag: u32, args: &[ExprId]) -> IrVal {
        let total_slots = self.g.env.enums[en_id.0 as usize].total_slots;
        let dst_ptr = self.alloc_temp_slots(total_slots);
        let tag_reg = self.new_vreg();
        self.emit(Inst::ConstInt {
            dst: tag_reg,
            val: tag as i64,
        });
        self.emit(Inst::Store64 {
            src: tag_reg,
            addr: dst_ptr,
            offset: 0,
        });
        if let Some(&pexpr) = args.first() {
            let pty = self.g.cf.meta(pexpr).ty;
            let pval = self.lower_expr(pexpr);
            match pval {
                IrVal::Scalar(v) => {
                    self.emit(Inst::Store64 {
                        src: v,
                        addr: dst_ptr,
                        offset: 8,
                    });
                }
                IrVal::AggPtr(src_p) => {
                    let pslots = self.g.env.size_slots(pty);
                    self.copy_slots(dst_ptr, 8, src_p, 0, pslots);
                }
                IrVal::Unit => {}
            }
        }
        IrVal::AggPtr(dst_ptr)
    }

    pub(super) fn lower_service_wire(&mut self, struct_id: StructId, args: &[ExprId]) -> IrVal {
        let total_slots = self.g.env.structs[struct_id.0 as usize].total_slots;
        let dst_ptr = self.alloc_temp_slots(total_slots);
        let fields = self.g.env.structs[struct_id.0 as usize].fields.clone();
        for (i, finfo) in fields.iter().enumerate() {
            if let Some(&arg_e) = args.get(i) {
                let aval = self.lower_expr(arg_e);
                let byte_off = (finfo.slot_offset * 8) as i32;
                match aval {
                    IrVal::Scalar(v) => {
                        self.emit(Inst::Store64 {
                            src: v,
                            addr: dst_ptr,
                            offset: byte_off,
                        });
                    }
                    IrVal::AggPtr(src_p) => {
                        let fslots = self.g.env.size_slots(finfo.ty);
                        self.copy_slots(dst_ptr, byte_off, src_p, 0, fslots);
                    }
                    IrVal::Unit => {}
                }
            }
        }
        IrVal::AggPtr(dst_ptr)
    }

    pub(super) fn lower_json_schema(&mut self, struct_id: StructId) -> IrVal {
        let schema = build_struct_json_schema(struct_id, self.g.env, self.g.interner);
        let (sp, sl) = self.emit_const_str_pair(&schema);
        let tmp = self.alloc_temp_slots(2);
        self.emit(Inst::Store64 {
            src: sp,
            addr: tmp,
            offset: 0,
        });
        self.emit(Inst::Store64 {
            src: sl,
            addr: tmp,
            offset: 8,
        });
        IrVal::AggPtr(tmp)
    }
}

pub(super) fn build_struct_json_schema(
    sid: StructId,
    env: &GlobalEnv,
    interner: &Interner,
) -> String {
    let sinfo = &env.structs[sid.0 as usize];
    let mut props = Vec::with_capacity(sinfo.fields.len());
    let mut reqs = Vec::with_capacity(sinfo.fields.len());
    for f in &sinfo.fields {
        let fname = escape_json_string(interner.resolve(f.name));
        let fschema = match *env.ty(f.ty) {
            Ty::I64 => "{\"type\":\"integer\"}".to_string(),
            Ty::F64 => "{\"type\":\"number\"}".to_string(),
            Ty::Bool => "{\"type\":\"boolean\"}".to_string(),
            Ty::Str => "{\"type\":\"string\"}".to_string(),
            Ty::Struct(inner) => build_struct_json_schema(inner, env, interner),
            _ => "{}".to_string(),
        };
        props.push(format!("\"{}\":{}", fname, fschema));
        reqs.push(format!("\"{}\"", fname));
    }
    format!(
        "{{\"type\":\"object\",\"properties\":{{{}}},\"required\":[{}],\"additionalProperties\":false}}",
        props.join(","),
        reqs.join(",")
    )
}
