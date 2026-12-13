// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::sema::{PortId, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrVal};

impl<'a> FnLower<'a> {
    pub(super) fn lower_extern_c(
        &mut self,
        sym_name: Sym,
        args: &[ExprId],
        ret_ty: TypeId,
    ) -> IrVal {
        let sym_str = self.g.interner.resolve(sym_name);
        let (sym_ptr, sym_len) = self.emit_const_str_pair(sym_str);
        let argc_v = self.new_vreg();
        self.emit(Inst::ConstInt {
            dst: argc_v,
            val: args.len() as i64,
        });
        let mut flat = Vec::with_capacity(args.len() + 3);
        flat.push(sym_ptr);
        flat.push(sym_len);
        flat.push(argc_v);
        for &arg_e in args {
            let aval = self.lower_expr(arg_e);
            flat.push(self.unwrap_scalar(aval));
        }
        let (dst, ret_slots) = if ret_ty == TypeId::UNIT {
            (None, 0)
        } else {
            (Some(self.new_vreg()), 1)
        };
        self.emit(Inst::RtCall {
            dst,
            op: RtOp::ExternCCall as u32,
            args: flat,
            ret_slots,
        });
        dst.map_or(IrVal::Unit, IrVal::Scalar)
    }

    pub(super) fn lower_plugin_load(&mut self, port_id: PortId, args: &[ExprId]) -> IrVal {
        let mut flat = Vec::with_capacity(5);
        if let Some(&arg_e) = args.first() {
            let pval = self.lower_expr(arg_e);
            self.push_ir_val_to_rt(pval, TypeId::STR, &mut flat);
        } else {
            let (p, l) = self.emit_const_str_pair("");
            flat.push(p);
            flat.push(l);
        }
        let port_decl = &self.g.ast.ports[port_id.0 as usize];
        let abi = crate::sdk::compute_port_abi_hash(port_decl, self.g.ast, self.g.interner);
        let abi_hex = crate::sdk::hex_encode(&abi);
        let (abi_p, abi_l) = self.emit_const_str_pair(&abi_hex);
        flat.push(abi_p);
        flat.push(abi_l);
        let caller_caps = self.g.fdecl.cap_mask.unwrap_or_else(|| {
            self.g.ast.mod_caps.iter().filter(|(m, _)| *m == self.g.fdecl.mod_id)
                .map(|&(_, c)| c).reduce(|a, b| a | b).unwrap_or(crate::coc::CAP_ALL)
        });
        let cap_v = self.new_vreg();
        self.emit(Inst::ConstInt {
            dst: cap_v,
            val: caller_caps as i64,
        });
        flat.push(cap_v);
        let dst = self.new_vreg();
        self.emit(Inst::RtCall {
            dst: Some(dst),
            op: RtOp::PluginLoad as u32,
            args: flat,
            ret_slots: 1,
        });
        IrVal::Scalar(dst)
    }
}
