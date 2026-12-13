// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

const CANVAS_RECT_PARAMS: &[TypeId] = &[
    TypeId::I64,
    TypeId::F64,
    TypeId::F64,
    TypeId::F64,
    TypeId::F64,
];
const CANVAS_TEXT_PARAMS: &[TypeId] = &[TypeId::I64, TypeId::STR, TypeId::F64, TypeId::F64];

fn resolve_dom_ui_op(mname: &str) -> Option<(RtOp, &'static [TypeId], TypeId)> {
    match mname {
        "mount" => Some((RtOp::UiMount, &[TypeId::STR], TypeId::I64)),
        "el" => Some((RtOp::UiEl, &[TypeId::STR], TypeId::I64)),
        "set_text" => Some((RtOp::UiSetText, &[TypeId::I64, TypeId::STR], TypeId::UNIT)),
        "set_attr" => Some((
            RtOp::UiSetAttr,
            &[TypeId::I64, TypeId::STR, TypeId::STR],
            TypeId::UNIT,
        )),
        "append" => Some((RtOp::UiAppend, &[TypeId::I64, TypeId::I64], TypeId::UNIT)),
        "render_html" => Some((RtOp::UiRenderHtml, &[TypeId::I64], TypeId::STR)),
        _ => None,
    }
}

fn resolve_canvas_ui_op(mname: &str) -> Option<(RtOp, &'static [TypeId], TypeId)> {
    match mname {
        "canvas_clear" => Some((RtOp::UiCanvasClear, &[TypeId::I64], TypeId::UNIT)),
        "canvas_rect" => Some((RtOp::UiCanvasRect, CANVAS_RECT_PARAMS, TypeId::UNIT)),
        "canvas_text" => Some((RtOp::UiCanvasText, CANVAS_TEXT_PARAMS, TypeId::UNIT)),
        _ => None,
    }
}

impl<'a> FnChecker<'a> {
    pub(super) fn check_ui_path_calls(
        &mut self,
        eid: ExprId,
        ns: Sym,
        member_span: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if ns != self.interner.kw.mod_ui {
            return None;
        }
        let Some((op, params, ret)) =
            resolve_dom_ui_op(mname).or_else(|| resolve_canvas_ui_op(mname))
        else {
            self.diags.push(Diagnostic::error(
                "E0425",
                member_span,
                format!("unknown `ui::` function `{}`", mname),
            ));
            return Some(TypeId::ERROR);
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt {
            op,
            extra_const0: None,
            recv_mode: ReceiverBorrow::None,
        });
        Some(ret)
    }
}
