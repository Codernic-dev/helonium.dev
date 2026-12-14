// SPDX-License-Identifier: Apache-2.0
//! Safe slice-splitting parallel helpers backed by `par_pool::par_for`.

use super::par_pool::par_for;
use std::sync::Mutex;

const TARGET_CHUNKS: usize = 32;
type SlotList<S> = Vec<Mutex<(usize, S)>>;

fn split_chunk_items(n: usize, min_items: usize) -> Option<usize> {
    let min_w = min_items.max(1);
    if n <= min_w {
        return None;
    }
    let chunk_items = n.div_ceil(TARGET_CHUNKS).max(min_w);
    if n.div_ceil(chunk_items) <= 1 { None } else { Some(chunk_items) }
}

fn run_slots<S: Default + Send, F: Fn(usize, S) + Sync>(slots: Vec<Mutex<(usize, S)>>, f: F) {
    par_for(slots.len(), 1, |s, e| {
        for slot in &slots[s..e] {
            let (idx, item) = {
                let mut g = slot.lock().unwrap_or_else(|err| err.into_inner());
                (g.0, std::mem::take(&mut g.1))
            };
            f(idx, item);
        }
    });
}

/// Runs `f(start_item, chunk)` over disjoint mutable chunks of `slice` grouped by `stride`.
pub fn par_chunks_mut<T: Send, F: Fn(usize, &mut [T]) + Sync>(
    slice: &mut [T],
    stride: usize,
    min_items: usize,
    f: F,
) {
    let n = slice.len().checked_div(stride).unwrap_or(0);
    if n == 0 {
        return;
    }
    let slice = &mut slice[..n * stride];
    let Some(chunk_items) = split_chunk_items(n, min_items) else {
        f(0, slice);
        return;
    };
    let slots: SlotList<&mut [T]> = slice
        .chunks_mut(chunk_items * stride)
        .enumerate()
        .map(|(i, c)| Mutex::new((i * chunk_items, c)))
        .collect();
    run_slots(slots, f);
}

/// Runs `f(start_item, c1, c2)` over two aligned mutable slices grouped by `stride1` and `stride2`.
pub fn par_chunks_mut2<T1: Send, T2: Send, F: Fn(usize, &mut [T1], &mut [T2]) + Sync>(
    s1: &mut [T1],
    stride1: usize,
    s2: &mut [T2],
    stride2: usize,
    min_items: usize,
    f: F,
) {
    let n = s1.len().checked_div(stride1).unwrap_or(0);
    if n == 0 {
        return;
    }
    let s1 = &mut s1[..n * stride1];
    let s2_len = (n * stride2).min(s2.len());
    let s2 = &mut s2[..s2_len];
    let Some(chunk_items) = split_chunk_items(n, min_items) else {
        f(0, s1, s2);
        return;
    };
    let it1 = s1.chunks_mut(chunk_items * stride1);
    let slots: SlotList<(&mut [T1], &mut [T2])> = if stride2 == 0 {
        it1.enumerate().map(|(i, c1)| Mutex::new((i * chunk_items, (c1, &mut [][..])))).collect()
    } else {
        it1.zip(s2.chunks_mut(chunk_items * stride2))
            .enumerate()
            .map(|(i, (c1, c2))| Mutex::new((i * chunk_items, (c1, c2))))
            .collect()
    };
    run_slots(slots, |idx, (c1, c2)| f(idx, c1, c2));
}

/// Runs `f(start_item, c1, c2, c3)` over three aligned mutable slices sharing `stride`.
pub fn par_chunks_mut3<T1: Send, T2: Send, T3: Send, F: Fn(usize, &mut [T1], &mut [T2], &mut [T3]) + Sync>(
    s1: &mut [T1],
    s2: &mut [T2],
    s3: &mut [T3],
    stride: usize,
    min_items: usize,
    f: F,
) {
    let n = s1.len().min(s2.len()).min(s3.len()).checked_div(stride).unwrap_or(0);
    if n == 0 {
        return;
    }
    let lim = n * stride;
    let (s1, s2, s3) = (&mut s1[..lim], &mut s2[..lim], &mut s3[..lim]);
    let Some(chunk_items) = split_chunk_items(n, min_items) else {
        f(0, s1, s2, s3);
        return;
    };
    let step = chunk_items * stride;
    let slots: SlotList<(&mut [T1], &mut [T2], &mut [T3])> = s1
        .chunks_mut(step)
        .zip(s2.chunks_mut(step))
        .zip(s3.chunks_mut(step))
        .enumerate()
        .map(|(i, ((c1, c2), c3))| Mutex::new((i * chunk_items, (c1, c2, c3))))
        .collect();
    run_slots(slots, |idx, (c1, c2, c3)| f(idx, c1, c2, c3));
}

#[cfg(test)]
mod tests {
    use super::{par_chunks_mut, par_chunks_mut2, par_chunks_mut3};

    #[test]
    fn par_chunks_covers_all_elements() {
        let mut a = vec![0usize; 200];
        par_chunks_mut(&mut a, 2, 1, |start, chunk| {
            for (k, pair) in chunk.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                pair[0] = start + k;
                pair[1] = (start + k) * 10;
            }
        });
        assert_eq!(a[0..4], [0, 0, 1, 10]);
        assert_eq!(a[198..200], [99, 990]);

        let (mut b, mut c) = (vec![0usize; 64], Vec::<usize>::new());
        par_chunks_mut2(&mut b, 1, &mut c, 0, 1, |start, bc, cc| {
            assert!(cc.is_empty());
            for (k, slot) in bc.iter_mut().enumerate() { *slot = start + k + 1; }
        });
        assert_eq!(b.iter().sum::<usize>(), 64 * 65 / 2);

        let (mut x, mut y, mut z) = (vec![1i64; 70], vec![2i64; 70], vec![0i64; 70]);
        par_chunks_mut3(&mut x, &mut y, &mut z, 1, 1, |s, xc, yc, zc| {
            for k in 0..xc.len() { zc[k] = xc[k] + yc[k] + (s + k) as i64; }
        });
        assert_eq!(z[69], 72);
    }
}
