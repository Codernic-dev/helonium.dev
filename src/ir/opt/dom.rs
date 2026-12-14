// SPDX-License-Identifier: Apache-2.0

use super::cfg::BasicBlock;

const UNDEF: usize = usize::MAX;

pub struct DomTree {
    pub rpo: Vec<usize>,
    pub idom: Vec<usize>,
    pub children: Vec<Vec<usize>>,
}

fn dfs_postorder(
    b: usize,
    blocks: &[BasicBlock],
    visited: &mut [bool],
    postorder: &mut Vec<usize>,
) {
    visited[b] = true;
    for &s in &blocks[b].succs {
        if !visited[s] {
            dfs_postorder(s, blocks, visited, postorder);
        }
    }
    postorder.push(b);
}

fn intersect(mut b1: usize, mut b2: usize, rpo_num: &[usize], idom: &[usize]) -> usize {
    while b1 != b2 {
        while rpo_num[b1] > rpo_num[b2] {
            b1 = idom[b1];
        }
        while rpo_num[b2] > rpo_num[b1] {
            b2 = idom[b2];
        }
    }
    b1
}

fn compute_idom(blocks: &[BasicBlock], rpo: &[usize], rpo_num: &[usize]) -> Vec<usize> {
    let mut idom = vec![UNDEF; blocks.len()];
    idom[0] = 0;
    let mut changed = true;
    while changed {
        changed = false;
        for &b in rpo.iter().skip(1) {
            let mut new_idom = UNDEF;
            for &p in &blocks[b].preds {
                if idom[p] == UNDEF {
                    continue;
                }
                new_idom = if new_idom == UNDEF {
                    p
                } else {
                    intersect(p, new_idom, rpo_num, &idom)
                };
            }
            if new_idom != UNDEF && idom[b] != new_idom {
                idom[b] = new_idom;
                changed = true;
            }
        }
    }
    idom
}

pub fn build_dom_tree(blocks: &[BasicBlock]) -> DomTree {
    let n = blocks.len();
    if n == 0 {
        return DomTree { rpo: Vec::new(), idom: Vec::new(), children: Vec::new() };
    }
    let mut visited = vec![false; n];
    let mut postorder = Vec::with_capacity(n);
    dfs_postorder(0, blocks, &mut visited, &mut postorder);
    postorder.reverse();
    let rpo = postorder;
    let mut rpo_num = vec![UNDEF; n];
    for (idx, &b) in rpo.iter().enumerate() {
        rpo_num[b] = idx;
    }
    let idom = compute_idom(blocks, &rpo, &rpo_num);
    let mut children = vec![Vec::new(); n];
    for &b in rpo.iter().skip(1) {
        if idom[b] != UNDEF {
            children[idom[b]].push(b);
        }
    }
    DomTree { rpo, idom, children }
}
