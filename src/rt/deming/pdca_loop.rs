// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};
use super::tensor_ops::{get_tensor, with_tensor_mut, TensorData};

#[derive(Clone, Debug)]
pub struct PdcaTrainerData {
    pub tol: f64,
    pub best_loss: f64,
    pub snapshot: Option<TensorData>,
    pub rollbacks: i64,
}

static PDCA_TABLE: OnceLock<Mutex<Vec<Option<PdcaTrainerData>>>> = OnceLock::new();

fn table() -> &'static Mutex<Vec<Option<PdcaTrainerData>>> {
    PDCA_TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        v.push(None);
        Mutex::new(v)
    })
}

pub fn alloc_pdca(data: PdcaTrainerData) -> u64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(data));
    id
}

pub fn pdca_new(tol: f64) -> u64 {
    alloc_pdca(PdcaTrainerData {
        tol,
        best_loss: f64::INFINITY,
        snapshot: None,
        rollbacks: 0,
    })
}

pub fn pdca_plan_snapshot(pdca_h: u64, weights_h: u64) {
    let snap = get_tensor(weights_h);
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(ref mut pdca)) = g.get_mut(pdca_h as usize) {
        pdca.snapshot = snap;
    }
}

pub fn pdca_check_and_act(pdca_h: u64, weights_h: u64, val_loss: f64) -> bool {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(ref mut pdca)) = g.get_mut(pdca_h as usize) else { return false; };
    if val_loss <= pdca.best_loss + pdca.tol {
        pdca.best_loss = val_loss.min(pdca.best_loss);
        pdca.snapshot = get_tensor(weights_h);
        true
    } else {
        if let Some(ref snap) = pdca.snapshot {
            let snap_copy = snap.clone();
            with_tensor_mut(weights_h, |w| *w = snap_copy);
        }
        pdca.rollbacks += 1;
        false
    }
}

pub fn pdca_best_loss(pdca_h: u64) -> f64 {
    let g = table().lock().unwrap_or_else(|e| e.into_inner());
    g.get(pdca_h as usize).and_then(|opt| opt.as_ref().map(|p| p.best_loss)).unwrap_or(f64::INFINITY)
}

pub fn pdca_rollbacks(pdca_h: u64) -> i64 {
    let g = table().lock().unwrap_or_else(|e| e.into_inner());
    g.get(pdca_h as usize).and_then(|opt| opt.as_ref().map(|p| p.rollbacks)).unwrap_or(0)
}
