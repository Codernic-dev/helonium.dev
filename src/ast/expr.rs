// SPDX-License-Identifier: Apache-2.0

use crate::intern::Sym;
use crate::span::Span;
use super::ids::{AssignOp, BinOp, ExprId, StmtId, TypeRefId, UnOp};

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<StmtId>,
    pub tail: Option<ExprId>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Pattern {
    Wildcard(Span),
    Variant {
        enum_name: Sym,
        variant: Sym,
        binding: Option<Sym>,
        span: Span,
    },
    Int(i64, Span),
    Bool(bool, Span),
}

#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pat: Pattern,
    pub body: ExprId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct ClosureParam {
    pub name: Sym,
    pub mutable: bool,
    pub ty: Option<TypeRefId>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Expr {
    Int(i64),
    Float(u64),
    Bool(bool),
    Str(Sym),
    Unit,
    Var(Sym),
    Field {
        base: ExprId,
        field: Sym,
    },
    MethodCall {
        receiver: ExprId,
        method: Sym,
        method_span: Span,
        args: Vec<ExprId>,
    },
    PathCall {
        ns: Sym,
        ns_span: Span,
        type_arg: Option<TypeRefId>,
        type_arg2: Option<TypeRefId>,
        member: Sym,
        member_span: Span,
        has_parens: bool,
        args: Vec<ExprId>,
    },
    StructInit {
        name: Sym,
        type_args: Vec<TypeRefId>,
        fields: Vec<(Sym, ExprId, Span)>,
    },
    Borrow {
        mutable: bool,
        expr: ExprId,
    },
    Unary {
        op: UnOp,
        expr: ExprId,
    },
    Binary {
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
    },
    Call {
        callee: Sym,
        callee_span: Span,
        type_args: Vec<TypeRefId>,
        args: Vec<ExprId>,
    },
    Block(Block),
    If {
        cond: ExprId,
        then_blk: Block,
        else_expr: Option<ExprId>,
    },
    Match {
        scrutinee: ExprId,
        arms: Vec<MatchArm>,
    },
    Try(ExprId),
    Closure {
        is_move: bool,
        params: Vec<ClosureParam>,
        ret_ty: Option<TypeRefId>,
        body: Block,
    },
    Hole,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let {
        name: Sym,
        name_span: Span,
        mutable: bool,
        ty: Option<TypeRefId>,
        init: ExprId,
    },
    Assign {
        target: ExprId,
        op: AssignOp,
        value: ExprId,
    },
    While {
        cond: ExprId,
        body: Block,
    },
    Loop {
        body: Block,
    },
    Break,
    Continue,
    Return(Option<ExprId>),
    Expr(ExprId),
}
