// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Block, Expr, ExprId, Pattern};
use crate::loader::LoadedProject;
use super::lower_types::{extract_call_props, format_simple_expr};
use super::{UiMatchArmIr, UiNodeIr};

pub fn lower_block_to_ui_node(project: &LoadedProject, blk: &Block) -> UiNodeIr {
    let mut base = if let Some(tail) = blk.tail {
        lower_expr_to_ui_node(project, tail)
    } else {
        lower_block_stmt_tail(project, blk)
    };
    for &sid in blk.stmts.iter().rev() {
        if let crate::ast::Stmt::Let { name, init, .. } = project.ast.stmt(sid) {
            let lhs = project.interner.resolve(*name);
            let rhs = format_simple_expr(project, *init);
            base = UiNodeIr {
                kind: "let".to_string(),
                text_expr: Some(format!("{lhs}={rhs}")),
                children: vec![base],
                ..Default::default()
            };
        }
    }
    base
}

fn lower_block_stmt_tail(project: &LoadedProject, blk: &Block) -> UiNodeIr {
    for &sid in blk.stmts.iter().rev() {
        match project.ast.stmt(sid) {
            crate::ast::Stmt::Return(Some(e)) | crate::ast::Stmt::Expr(e) => {
                return lower_expr_to_ui_node(project, *e);
            }
            _ => {}
        }
    }
    UiNodeIr { kind: "empty".to_string(), ..Default::default() }
}

pub fn lower_expr_to_ui_node(project: &LoadedProject, eid: ExprId) -> UiNodeIr {
    match project.ast.expr(eid) {
        Expr::Call { callee, args, .. } => {
            lower_builder_call(project, project.interner.resolve(*callee), args)
        }
        Expr::PathCall { member, args, .. } => {
            lower_builder_call(project, project.interner.resolve(*member), args)
        }
        Expr::Match { scrutinee, arms } => lower_match_node(project, *scrutinee, arms),
        Expr::If { cond, then_blk, else_expr } => lower_if_node(project, *cond, then_blk, *else_expr),
        Expr::Block(blk) => lower_block_to_ui_node(project, blk),
        _ => UiNodeIr {
            kind: "text".to_string(),
            text_expr: Some(format_simple_expr(project, eid)),
            ..Default::default()
        },
    }
}

fn lower_if_node(
    project: &LoadedProject,
    cond: ExprId,
    then_blk: &Block,
    else_expr: Option<ExprId>,
) -> UiNodeIr {
    let mut children = vec![lower_block_to_ui_node(project, then_blk)];
    if let Some(el) = else_expr {
        children.push(lower_expr_to_ui_node(project, el));
    }
    UiNodeIr {
        kind: "cond".to_string(),
        text_expr: Some(format_simple_expr(project, cond)),
        children,
        ..Default::default()
    }
}

fn lower_builder_call(project: &LoadedProject, cname: &str, args: &[ExprId]) -> UiNodeIr {
    if let Some(node) = lower_container_call(project, cname, args) {
        return node;
    }
    lower_leaf_call(project, cname, args)
}

fn lower_container_call(project: &LoadedProject, cname: &str, args: &[ExprId]) -> Option<UiNodeIr> {
    match cname {
        "stack" | "stack2" | "stack3" | "row" | "row2" | "card" => {
            let kind = cname.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
            let styles = args.first().map(|&a| extract_styles(project, a)).unwrap_or_default();
            let children = args.iter().skip(1).map(|&a| lower_expr_to_ui_node(project, a)).collect();
            Some(UiNodeIr { kind, styles, children, ..Default::default() })
        }
        "modal" => Some(UiNodeIr {
            kind: "modal".to_string(),
            text_expr: args.first().map(|&a| format_simple_expr(project, a)),
            a11y_label: args.get(1).and_then(|&a| extract_a11y_label(project, a)),
            a11y_role: Some("dialog".to_string()),
            children: args.get(2).map(|&a| vec![lower_expr_to_ui_node(project, a)]).unwrap_or_default(),
            ..Default::default()
        }),
        _ => None,
    }
}

fn lower_leaf_call(project: &LoadedProject, cname: &str, args: &[ExprId]) -> UiNodeIr {
    match cname {
        "text" | "badge" | "slot" => UiNodeIr {
            kind: cname.to_string(),
            text_expr: args.first().map(|&a| format_simple_expr(project, a)),
            styles: args.get(1).map(|&a| extract_styles(project, a)).unwrap_or_default(),
            ..Default::default()
        },
        "button" | "input" | "image" => UiNodeIr {
            kind: cname.to_string(), text_expr: args.first().map(|&a| format_simple_expr(project, a)),
            a11y_label: args.get(1).and_then(|&a| extract_a11y_label(project, a)),
            a11y_role: Some(if cname == "image" { "img" } else { cname }.to_string()), ..Default::default()
        },
        "button_action" | "input_bound" => {
            let key = if cname == "button_action" { "action" } else { "on_change" };
            let ev = args.get(1).map(|&a| format_simple_expr(project, a)).unwrap_or_default();
            UiNodeIr {
                kind: if cname == "button_action" { "button" } else { "input" }.to_string(),
                text_expr: args.first().map(|&a| format_simple_expr(project, a)),
                styles: vec![(key.into(), ev)],
                a11y_label: args.get(2).and_then(|&a| extract_a11y_label(project, a)),
                a11y_role: Some(if cname == "button_action" { "button" } else { "input" }.to_string()), ..Default::default()
            }
        }
        "link" => UiNodeIr {
            kind: "link".to_string(), text_expr: args.first().map(|&a| format_simple_expr(project, a)),
            a11y_label: args.get(2).and_then(|&a| extract_a11y_label(project, a)),
            a11y_role: Some("link".to_string()), ..Default::default()
        },
        "extern_mount" | "brick" => UiNodeIr {
            kind: "extern".to_string(), extern_ref: args.first().map(|&a| format_simple_expr(project, a)),
            a11y_label: args.get(1).map(|&a| extract_a11y_label(project, a).unwrap_or_else(|| format_simple_expr(project, a))), ..Default::default()
        },
        _ => UiNodeIr {
            kind: "component_call".to_string(), text_expr: Some(cname.to_string()),
            styles: args.first().map(|&a| extract_call_props(project, a)).unwrap_or_default(), ..Default::default()
        },
    }
}

fn lower_match_node(project: &LoadedProject, scrutinee: ExprId, arms: &[crate::ast::MatchArm]) -> UiNodeIr {
    let mut lowered_arms = Vec::new();
    for arm in arms {
        let (variant, binding) = match &arm.pat {
            Pattern::Variant { variant, binding, .. } => (
                project.interner.resolve(*variant).to_string(),
                binding.map(|b| project.interner.resolve(b).to_string()),
            ),
            Pattern::Wildcard(_) => ("_".to_string(), None),
            Pattern::Int(n, _) => (n.to_string(), None),
            Pattern::Bool(b, _) => (b.to_string(), None),
        };
        lowered_arms.push(UiMatchArmIr { variant, binding, node: lower_expr_to_ui_node(project, arm.body) });
    }
    UiNodeIr {
        kind: "match".to_string(),
        text_expr: Some(format_simple_expr(project, scrutinee)),
        arms: lowered_arms,
        ..Default::default()
    }
}

fn extract_styles(project: &LoadedProject, eid: ExprId) -> Vec<(String, String)> {
    match project.ast.expr(eid) {
        Expr::PathCall { ns, member, .. } => {
            vec![(project.interner.resolve(*ns).to_string(), project.interner.resolve(*member).to_string())]
        }
        Expr::StructInit { fields, .. } => fields
            .iter()
            .map(|(k, ve, _)| (project.interner.resolve(*k).to_string(), format_simple_expr(project, *ve)))
            .collect(),
        _ => Vec::new(),
    }
}

fn extract_a11y_label(project: &LoadedProject, eid: ExprId) -> Option<String> {
    if let Expr::PathCall { args, .. } = project.ast.expr(eid) {
        return args.first().map(|&a| format_simple_expr(project, a));
    }
    None
}
