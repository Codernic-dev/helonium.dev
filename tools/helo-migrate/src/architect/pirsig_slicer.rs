// Copyright (c) Tadeop. All rights reserved.
// Pirsig Module File Budget Enforcer (`O001` <= 200 lines per `.hl` file).

use std::collections::BTreeMap;
use crate::model::{MigProject, MigRole};

const SAFE_FILE_BUDGET: usize = 165;

pub fn enforce_module_line_budgets(proj: &mut MigProject) {
    let mut bucket_lines: BTreeMap<(MigRole, String), usize> = BTreeMap::new();
    for s in &proj.structs {
        *bucket_lines.entry((s.role, s.module_stem.clone())).or_insert(8) += s.fields.len() + 5;
    }
    for e in &proj.enums {
        *bucket_lines.entry((MigRole::Domain, e.module_stem.clone())).or_insert(8) += e.variants.len() + 4;
    }
    for f in &proj.funcs {
        *bucket_lines.entry((f.role, f.module_stem.clone())).or_insert(8) += f.body_lines.len() + 5;
    }

    let oversized: Vec<(MigRole, String)> = bucket_lines
        .into_iter()
        .filter(|((role, _), lines)| *role != MigRole::Main && *lines > SAFE_FILE_BUDGET)
        .map(|(k, _)| k)
        .collect();

    for (role, stem) in oversized {
        split_free_functions_in_bucket(proj, role, &stem);
    }
}

fn split_free_functions_in_bucket(proj: &mut MigProject, role: MigRole, stem: &str) {
    let mut acc_lines = 12usize;
    for s in &proj.structs {
        if s.role == role && s.module_stem == stem { acc_lines += s.fields.len() + 5; }
    }
    for e in &proj.enums {
        if role == MigRole::Domain && e.module_stem == stem { acc_lines += e.variants.len() + 4; }
    }
    for f in &proj.funcs {
        if f.role == role && f.module_stem == stem && f.impl_target.is_some() {
            acc_lines += f.body_lines.len() + 5;
        }
    }

    let mut shard_idx = 1usize;
    let mut shard_lines = acc_lines;
    let mut created_shards = 0usize;

    for f in &mut proj.funcs {
        if f.role != role || f.module_stem != stem || f.impl_target.is_some() {
            continue;
        }
        let fn_cost = f.body_lines.len() + 5;
        if shard_lines + fn_cost > SAFE_FILE_BUDGET && shard_lines > 20 {
            shard_idx += 1;
            shard_lines = 12;
            created_shards += 1;
        }
        if shard_idx > 1 {
            f.module_stem = format!("{}_part{}", stem, shard_idx);
            f.is_pub = true;
        }
        shard_lines += fn_cost;
    }
    proj.sliced_files += created_shards;
}
