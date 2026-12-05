//! A layered (Sugiyama-style) layout of a directed graph, top to bottom: cycles broken by
//! reversing DFS back edges, ranks by longest path (sources pulled down to their successors),
//! links spanning ranks split by bend points ("dummy" nodes; a label is the middle one, with its
//! size), crossings reduced by barycentre sweeps (a bounded number, the best order kept), and
//! coordinates from weighted isotonic regression (pool adjacent violators): each node as near the
//! mean of its neighbours as the spacing allows — balanced, centred, long links straight. Ranks
//! are doubled (every link spans two at least): a label sits in the rank between its ends. The
//! caller turns the result for other directions.

use crate::{PointF, SizeF};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct LayerNode {
    /// Across the ranks.
    pub width: f64,
    /// Along the ranks.
    pub height: f64,
    /// Room kept right of it (self-loops).
    pub extra_after: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayerEdge {
    /// Different nodes.
    pub from: usize,
    pub to: usize,
    /// Ranks (before doubling).
    pub min_length: i32,
    /// Empty: no label.
    pub label: SizeF,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayerOptions {
    pub node_sep: f64,
    pub edge_sep: f64,
    pub rank_sep: f64,
    pub max_sweeps: i32,
    /// Nodes plus bends; more: `None`.
    pub max_nodes: usize,
}

impl Default for LayerOptions {
    fn default() -> Self {
        Self {
            node_sep: 40.0,
            edge_sep: 16.0,
            rank_sep: 48.0,
            max_sweeps: 16,
            max_nodes: 30000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct LayerResult {
    pub size: SizeF,
    /// Per node.
    pub centers: Vec<PointF>,
    /// Per edge: from `from` to `to`, bend points between.
    pub bends: Vec<Vec<PointF>>,
    /// Per edge: the label's centre.
    pub labels: Vec<Option<PointF>>,
    /// Per node.
    pub ranks: Vec<i32>,
}

/// `QSizeF::isEmpty()`: a side not above zero.
fn size_is_empty(s: SizeF) -> bool {
    s.width <= 0.0 || s.height <= 0.0
}

/// Positions nearest to `desired` (weighted least squares) keeping x[i+1] − x[i] ≥ sep[i]: pool
/// adjacent violators on desired − cumulative separation.
fn isotonic(desired: &[f64], weights: &[f64], sep: &[f64]) -> Vec<f64> {
    let n = desired.len();
    let mut offset = vec![0.0; n];
    for i in 1..n {
        offset[i] = offset[i - 1] + sep[i - 1];
    }
    struct Block {
        w: f64,
        wt: f64,
        count: usize,
    }
    let mean = |b: &Block| b.wt / b.w;
    let mut blocks: Vec<Block> = Vec::with_capacity(n);
    for i in 0..n {
        blocks.push(Block {
            w: weights[i],
            wt: weights[i] * (desired[i] - offset[i]),
            count: 1,
        });
        while blocks.len() >= 2 && mean(&blocks[blocks.len() - 2]) > mean(&blocks[blocks.len() - 1])
        {
            let top = blocks.pop().expect("two blocks");
            let b = blocks.last_mut().expect("one block");
            b.w += top.w;
            b.wt += top.wt;
            b.count += top.count;
        }
    }
    let mut out = vec![0.0; n];
    let mut i = 0;
    for b in &blocks {
        let m = mean(b);
        for _ in 0..b.count {
            out[i] = m + offset[i];
            i += 1;
        }
    }
    out
}

/// Crossings between the segments from one layer to the next (positions of their ends).
fn crossings(pairs: &mut [(usize, usize)], lower_size: usize) -> i64 {
    pairs.sort_unstable();
    let mut tree = vec![0i64; lower_size + 1]; // Fenwick tree over the lower layer's positions
    let mut count = 0i64;
    for (seen, &(_, b)) in (0i64..).zip(pairs.iter()) {
        // Segments already seen ending right of b cross this one.
        let mut at_most = 0;
        let mut i = b + 1;
        while i > 0 {
            at_most += tree[i];
            i -= i.isolate_lowest_one();
        }
        count += seen - at_most;
        let mut i = b + 1;
        while i <= lower_size {
            tree[i] += 1;
            i += i.isolate_lowest_one();
        }
    }
    count
}

pub(crate) fn layered(
    nodes: &[LayerNode],
    edges: &[LayerEdge],
    options: &LayerOptions,
) -> Option<LayerResult> {
    let n = nodes.len();
    let mut result = LayerResult {
        size: SizeF::default(),
        centers: vec![PointF::default(); n],
        bends: vec![Vec::new(); edges.len()],
        labels: vec![None; edges.len()],
        ranks: vec![0; n],
    };
    if n == 0 {
        return Some(result);
    }

    // 1. Cycles: DFS back edges reversed.
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (e, edge) in edges.iter().enumerate() {
        out[edge.from].push(e);
    }
    let mut reversed = vec![false; edges.len()];
    {
        let mut state = vec![0u8; n];
        let mut stack: Vec<(usize, usize)> = Vec::new();
        for root in 0..n {
            if state[root] != 0 {
                continue;
            }
            stack.push((root, 0));
            state[root] = 1;
            while let Some(&(v, next)) = stack.last() {
                if next < out[v].len() {
                    stack.last_mut().expect("on the stack").1 += 1;
                    let e = out[v][next];
                    let w = edges[e].to;
                    if state[w] == 1 {
                        reversed[e] = true;
                    } else if state[w] == 0 {
                        state[w] = 1;
                        stack.push((w, 0));
                    }
                } else {
                    state[v] = 2;
                    stack.pop();
                }
            }
        }
    }
    let tail = |e: usize| {
        if reversed[e] {
            edges[e].to
        } else {
            edges[e].from
        }
    };
    let head = |e: usize| {
        if reversed[e] {
            edges[e].from
        } else {
            edges[e].to
        }
    };
    let span = |e: usize| 2 * edges[e].min_length.clamp(1, 10);

    // 2. Ranks: longest path from the sources, then sources pulled down to their successors.
    let mut rank = vec![0i32; n];
    let mut outs: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut ins: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in 0..edges.len() {
        outs[tail(e)].push(e);
        ins[head(e)].push(e);
    }
    let mut order: Vec<usize> = Vec::with_capacity(n);
    {
        let mut indeg: Vec<usize> = ins.iter().map(Vec::len).collect();
        for (v, &d) in indeg.iter().enumerate() {
            if d == 0 {
                order.push(v);
            }
        }
        let mut k = 0;
        while k < order.len() {
            let v = order[k];
            for &e in &outs[v] {
                let w = head(e);
                rank[w] = rank[w].max(rank[v] + span(e));
                indeg[w] -= 1;
                if indeg[w] == 0 {
                    order.push(w);
                }
            }
            k += 1;
        }
    }
    for &v in order.iter().rev() {
        if !ins[v].is_empty() || outs[v].is_empty() {
            continue;
        }
        let mut r = i32::MAX;
        for &e in &outs[v] {
            r = r.min(rank[head(e)] - span(e));
        }
        rank[v] = r;
    }
    let min_rank = *rank.iter().min().expect("nodes");
    for r in &mut rank {
        *r -= min_rank;
    }
    let ranks = (*rank.iter().max().expect("nodes") + 1) as usize;

    // 3. Bends: a node in every rank a link passes; the label is the middle one.
    struct LNode {
        w: f64,
        h: f64,
        extra: f64,
        rank: i32,
        dummy: bool,
    }
    let mut ln: Vec<LNode> = nodes
        .iter()
        .zip(&rank)
        .map(|(node, &r)| LNode {
            w: node.width,
            h: node.height,
            extra: node.extra_after,
            rank: r,
            dummy: false,
        })
        .collect();
    let mut chains: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    let mut segments: Vec<(usize, usize, f64)> = Vec::new();
    let mut label_node: Vec<Option<usize>> = vec![None; edges.len()];
    for e in 0..edges.len() {
        let (a, b) = (tail(e), head(e));
        let (ra, rb) = (rank[a], rank[b]);
        let mid = ra + (rb - ra) / 2;
        let chain = &mut chains[e];
        chain.push(a);
        for r in ra + 1..rb {
            if ln.len() >= options.max_nodes {
                return None;
            }
            let label = r == mid && !size_is_empty(edges[e].label);
            ln.push(LNode {
                w: if label { edges[e].label.width } else { 0.0 },
                h: if label { edges[e].label.height } else { 0.0 },
                extra: 0.0,
                rank: r,
                dummy: true,
            });
            if label {
                label_node[e] = Some(ln.len() - 1);
            }
            chain.push(ln.len() - 1);
        }
        chain.push(b);
        for k in 0..chain.len() - 1 {
            let (da, db) = (ln[chain[k]].dummy, ln[chain[k + 1]].dummy);
            let weight = if da && db {
                8.0
            } else if da || db {
                2.0
            } else {
                1.0
            };
            segments.push((chain[k], chain[k + 1], weight));
        }
    }
    let total = ln.len();
    let mut preds: Vec<Vec<(usize, f64)>> = vec![Vec::new(); total];
    let mut succs: Vec<Vec<(usize, f64)>> = vec![Vec::new(); total];
    for &(from, to, weight) in &segments {
        succs[from].push((to, weight));
        preds[to].push((from, weight));
    }

    // 4. Order within the ranks: depth-first from the nodes in their order, then sweeps.
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); ranks];
    {
        let mut placed = vec![false; total];
        let mut stack: Vec<usize> = Vec::new();
        let mut visit_from = |root: usize, layers: &mut Vec<Vec<usize>>| {
            stack.push(root);
            while let Some(v) = stack.pop() {
                if placed[v] {
                    continue;
                }
                placed[v] = true;
                layers[ln[v].rank as usize].push(v);
                for &(s, _) in succs[v].iter().rev() {
                    if !placed[s] {
                        stack.push(s);
                    }
                }
            }
        };
        // Sources first (in their order), then whatever is left.
        for v in (0..n).filter(|&v| ins[v].is_empty()) {
            visit_from(v, &mut layers);
        }
        for v in 0..total {
            visit_from(v, &mut layers);
        }
    }
    let mut pos = vec![0usize; total];
    let index = |layers: &Vec<Vec<usize>>, pos: &mut Vec<usize>| {
        for layer in layers {
            for (i, &v) in layer.iter().enumerate() {
                pos[v] = i;
            }
        }
    };
    index(&layers, &mut pos);
    let count_crossings = |layers: &Vec<Vec<usize>>, pos: &Vec<usize>| {
        let mut c = 0;
        let mut pairs = Vec::new();
        for r in 0..ranks.saturating_sub(1) {
            pairs.clear();
            for &v in &layers[r] {
                for &(s, _) in &succs[v] {
                    pairs.push((pos[v], pos[s]));
                }
            }
            c += crossings(&mut pairs, layers[r + 1].len());
        }
        c
    };
    let mut best = count_crossings(&layers, &pos);
    let mut best_layers = layers.clone();
    let mut since_better = 0;
    let mut movable: Vec<(f64, usize)> = Vec::new(); // a layer's nodes with neighbours: barycentres
    let mut slots: Vec<usize> = Vec::new(); // and their places in the layer
    let mut sweep = 0;
    while sweep < options.max_sweeps && best > 0 && since_better < 4 {
        let down = sweep % 2 == 0;
        for step in 0..ranks.saturating_sub(1) {
            let r = if down { step + 1 } else { ranks - 2 - step };
            let layer = &mut layers[r];
            movable.clear();
            slots.clear();
            for (i, &v) in layer.iter().enumerate() {
                let nb = if down { &preds[v] } else { &succs[v] };
                if nb.is_empty() {
                    continue;
                }
                let sum: f64 = nb.iter().map(|&(u, _)| pos[u] as f64).sum();
                movable.push((sum / nb.len() as f64, v));
                slots.push(i);
            }
            movable.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            for (k, &slot) in slots.iter().enumerate() {
                layer[slot] = movable[k].1;
            }
            for (i, &v) in layer.iter().enumerate() {
                pos[v] = i;
            }
        }
        let c = count_crossings(&layers, &pos);
        if c < best {
            best = c;
            best_layers = layers.clone();
            since_better = 0;
        } else {
            since_better += 1;
        }
        sweep += 1;
    }
    let layers = best_layers;
    index(&layers, &mut pos);

    // 5. Coordinates across the ranks.
    let mut x = vec![0.0; total];
    let gap = |a: usize, b: usize| {
        let da = ln[a].dummy && ln[a].w == 0.0;
        let db = ln[b].dummy && ln[b].w == 0.0;
        if da && db {
            options.edge_sep
        } else if da || db {
            (options.node_sep + options.edge_sep) / 2.0
        } else {
            options.node_sep
        }
    };
    let separation = |a: usize, b: usize| ln[a].w / 2.0 + ln[a].extra + ln[b].w / 2.0 + gap(a, b);
    for layer in &layers {
        let mut at = 0.0;
        for i in 0..layer.len() {
            if i > 0 {
                at += separation(layer[i - 1], layer[i]);
            }
            x[layer[i]] = at;
        }
        for &v in layer {
            x[v] -= at / 2.0;
        }
    }
    let place = |x: &mut Vec<f64>, r: usize, use_preds: bool, use_succs: bool| {
        let layer = &layers[r];
        if layer.is_empty() {
            return;
        }
        let mut desired = vec![0.0; layer.len()];
        let mut weights = vec![0.0; layer.len()];
        let mut sep = vec![0.0; layer.len() - 1];
        for (i, &v) in layer.iter().enumerate() {
            let mut sum = 0.0;
            let mut wsum = 0.0;
            let mut add = |neighbours: &[(usize, f64)]| {
                for &(u, w) in neighbours {
                    sum += w * x[u];
                    wsum += w;
                }
            };
            if use_preds {
                add(&preds[v]);
            }
            if use_succs {
                add(&succs[v]);
            }
            desired[i] = if wsum > 0.0 { sum / wsum } else { x[v] };
            weights[i] = if wsum > 0.0 { wsum } else { 0.05 };
            if i > 0 {
                sep[i - 1] = separation(layer[i - 1], v);
            }
        }
        let placed = isotonic(&desired, &weights, &sep);
        for (i, &v) in layer.iter().enumerate() {
            x[v] = placed[i];
        }
    };
    for _ in 0..6 {
        for r in 1..ranks {
            place(&mut x, r, true, false);
        }
        for r in (0..ranks.saturating_sub(1)).rev() {
            place(&mut x, r, false, true);
        }
    }
    for _ in 0..2 {
        for r in 0..ranks {
            place(&mut x, r, true, true);
        }
    }

    // 6. Coordinates along the ranks.
    let mut row_height = vec![0.0f64; ranks];
    let mut row_top = vec![0.0; ranks];
    for v in &ln {
        let r = v.rank as usize;
        row_height[r] = row_height[r].max(v.h);
    }
    for r in 1..ranks {
        row_top[r] = row_top[r - 1] + row_height[r - 1] + options.rank_sep / 2.0;
    }
    let mut min_x = f64::MAX;
    let mut max_x = f64::MIN;
    for (v, node) in ln.iter().enumerate() {
        min_x = min_x.min(x[v] - node.w / 2.0);
        max_x = max_x.max(x[v] + node.w / 2.0 + node.extra);
    }
    let center = |v: usize| {
        let r = ln[v].rank as usize;
        PointF::new(x[v] - min_x, row_top[r] + row_height[r] / 2.0)
    };
    result.size = SizeF::new(max_x - min_x, row_top[ranks - 1] + row_height[ranks - 1]);
    for (v, c) in result.centers.iter_mut().enumerate() {
        *c = center(v);
    }
    for e in 0..edges.len() {
        let chain = &chains[e];
        let mut bends: Vec<PointF> = chain[1..chain.len() - 1]
            .iter()
            .map(|&k| center(k))
            .collect();
        if reversed[e] {
            bends.reverse();
        }
        result.bends[e] = bends;
        if let Some(l) = label_node[e] {
            result.labels[e] = Some(center(l));
        }
    }
    result.ranks = rank;
    Some(result)
}
