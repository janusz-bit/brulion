//! `ForceLayout` (`forcelayout.h`): a deterministic force-directed graph layout (the d3-force
//! model): many-body repulsion approximated with a Barnes–Hut quadtree (O(n log n) per tick), link
//! springs with degree-based strength and bias, a weak pull towards the origin (keeps components
//! and orphans together), velocity decay and a cooling `alpha`. Seedable: the same graph, seed and
//! number of ticks give the same positions on every platform that computes `sin`, `cos` and
//! `sqrt` alike (own LCG, no random crate, fixed iteration order). The arithmetic is the C++'s,
//! operation by operation, so the numbers are the C++'s (property tests pin them: no NaN,
//! bounded, deterministic for a seed).
//!
//! Dragging: `fix(i, x, y)` pins a node (velocity 0), `unfix(i)` releases it;
//! `set_alpha_target(0.3)` while dragging keeps the simulation warm (like d3's drag example).

use brulion_qt::geom::Rect;

const MAX_DEPTH: i32 = 40;

/// Stateless hash of (seed, i) to [-1, 1) — jitter of the start positions does not depend on the
/// order in which nodes are added.
fn hash_unit(seed: u32, i: u32, salt: u32) -> f64 {
    let mut z: u64 = (u64::from(seed) << 32)
        ^ u64::from(i).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (u64::from(salt) << 7);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// The simulation's parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    /// Many-body strength per node (negative = repulsion).
    pub charge: f64,
    /// Barnes–Hut accuracy (smaller = exact, slower).
    pub theta: f64,
    /// Below this, forces are clamped (no singularities).
    pub distance_min: f64,
    /// Repulsion is ignored beyond this distance.
    pub distance_max: f64,
    /// Rest length of the springs.
    pub link_distance: f64,
    /// Multiplies 1 / min(degree(source), degree(target)).
    pub link_strength_scale: f64,
    /// Pull towards (0, 0), per tick and alpha.
    pub gravity: f64,
    /// Gravity factor for nodes without links (they stay near).
    pub orphan_gravity: f64,
    /// Fraction of velocity lost per tick.
    pub velocity_decay: f64,
    /// The simulation stops below this.
    pub alpha_min: f64,
    /// 1 - 0.001^(1/300): about 300 ticks from 1 to `alpha_min`.
    pub alpha_decay: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            charge: -110.0,
            theta: 0.9,
            distance_min: 1.0,
            distance_max: 900.0,
            link_distance: 42.0,
            link_strength_scale: 1.0,
            gravity: 0.03,
            orphan_gravity: 4.0,
            velocity_decay: 0.4,
            alpha_min: 0.001,
            alpha_decay: 0.0228,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Cell {
    /// Square bounds.
    x0: f64,
    y0: f64,
    size: f64,
    /// Centre of the charges.
    cx: f64,
    cy: f64,
    /// Sum of the charges.
    charge: f64,
    child: [i32; 4],
    /// Leaf: first point (others via `next_point`), -1 when empty / internal.
    point: i32,
    leaf: bool,
}

impl Cell {
    fn new(x0: f64, y0: f64, size: f64) -> Self {
        Cell {
            x0,
            y0,
            size,
            cx: 0.0,
            cy: 0.0,
            charge: 0.0,
            child: [-1; 4],
            point: -1,
            leaf: true,
        }
    }
}

/// The layout (see the module docs).
#[derive(Debug, Clone)]
pub struct ForceLayout {
    params: Params,
    x: Vec<f64>,
    y: Vec<f64>,
    vx: Vec<f64>,
    vy: Vec<f64>,
    fx: Vec<f64>,
    fy: Vec<f64>,
    fixed: Vec<bool>,
    edges: Vec<(i32, i32)>,
    link_strength: Vec<f64>,
    link_bias: Vec<f64>,
    gravity_scale: Vec<f64>,
    cells: Vec<Cell>,
    next_point: Vec<i32>,
    stack: Vec<i32>,
    alpha: f64,
    alpha_target: f64,
    seed: u32,
    random: u32,
    rotation: f64,
    exact: bool,
}

impl Default for ForceLayout {
    fn default() -> Self {
        ForceLayout {
            params: Params::default(),
            x: Vec::new(),
            y: Vec::new(),
            vx: Vec::new(),
            vy: Vec::new(),
            fx: Vec::new(),
            fy: Vec::new(),
            fixed: Vec::new(),
            edges: Vec::new(),
            link_strength: Vec::new(),
            link_bias: Vec::new(),
            gravity_scale: Vec::new(),
            cells: Vec::new(),
            next_point: Vec::new(),
            stack: Vec::new(),
            alpha: 1.0,
            alpha_target: 0.0,
            seed: 1,
            random: 1,
            rotation: 0.0,
            exact: false,
        }
    }
}

impl ForceLayout {
    pub fn new() -> Self {
        ForceLayout::default()
    }

    pub fn params(&self) -> &Params {
        &self.params
    }

    pub fn params_mut(&mut self) -> &mut Params {
        &mut self.params
    }

    /// Deterministic pseudo-random number in [0, 1) (d3's LCG: a = 1664525, c = 1013904223,
    /// m = 2^32, exact in 32-bit arithmetic).
    pub fn random(&mut self) -> f64 {
        self.random = 1_664_525u32
            .wrapping_mul(self.random)
            .wrapping_add(1_013_904_223);
        f64::from(self.random) / 4_294_967_296.0
    }

    fn jiggle(&mut self) -> f64 {
        (self.random() - 0.5) * 1e-6
    }

    /// The start position of node `i` for the current seed (phyllotaxis + jitter): d3's
    /// phyllotaxis arrangement (initialRadius 10, golden angle), rotated by the seed, with a small
    /// seeded jitter.
    pub fn start_position(&self, i: usize) -> (f64, f64) {
        let golden = std::f64::consts::PI * (3.0 - 5.0f64.sqrt());
        let r = 10.0 * (0.5 + i as f64).sqrt();
        let a = i as f64 * golden + self.rotation;
        let jx = hash_unit(self.seed, i as u32, 1) * 2.0;
        let jy = hash_unit(self.seed, i as u32, 2) * 2.0;
        (r * a.cos() + jx, r * a.sin() + jy)
    }

    /// New graph: `node_count` nodes, undirected `edges` (pairs of node indices; self-loops and
    /// out-of-range pairs are ignored). Positions start on a phyllotaxis spiral rotated and
    /// jittered by `seed`; velocities 0; alpha 1.
    pub fn reset(&mut self, node_count: usize, edges: &[(i32, i32)], seed: u32) {
        self.reset_from(node_count, edges, seed, &[], &[], &[]);
    }

    /// Same, keeping positions where given: `xs[i]`, `ys[i]` (when `known[i]`) or the start
    /// position of node i. Used after the graph changed: carried-over nodes keep their place.
    pub fn reset_from(
        &mut self,
        node_count: usize,
        edges: &[(i32, i32)],
        seed: u32,
        xs: &[f64],
        ys: &[f64],
        known: &[bool],
    ) {
        let n = node_count;
        self.seed = if seed == 0 { 1 } else { seed };
        self.random = self.seed;
        self.rotation = (hash_unit(self.seed, 0x5eed, 3) + 1.0) * std::f64::consts::PI;
        self.x = vec![0.0; n];
        self.y = vec![0.0; n];
        self.vx = vec![0.0; n];
        self.vy = vec![0.0; n];
        self.fx = vec![0.0; n];
        self.fy = vec![0.0; n];
        self.fixed = vec![false; n];
        for i in 0..n {
            let kept = known.get(i).copied().unwrap_or(false) && i < xs.len() && i < ys.len();
            let (x, y) = if kept {
                (xs[i], ys[i])
            } else {
                self.start_position(i)
            };
            self.x[i] = x;
            self.y[i] = y;
        }

        // Undirected, deduplicated, sorted (deterministic order whatever the input order).
        self.edges.clear();
        self.edges.reserve(edges.len());
        for &(a, b) in edges {
            if a == b || a < 0 || b < 0 || a as usize >= n || b as usize >= n {
                continue;
            }
            self.edges.push((a.min(b), a.max(b)));
        }
        self.edges.sort_unstable();
        self.edges.dedup();

        let mut count = vec![0i32; n];
        for &(a, b) in &self.edges {
            count[a as usize] += 1;
            count[b as usize] += 1;
        }
        self.link_strength = Vec::with_capacity(self.edges.len());
        self.link_bias = Vec::with_capacity(self.edges.len());
        for &(a, b) in &self.edges {
            let cs = count[a as usize];
            let ct = count[b as usize];
            self.link_strength.push(1.0 / f64::from(cs.min(ct).max(1)));
            self.link_bias.push(f64::from(cs) / f64::from(cs + ct));
        }
        let orphan = self.params.orphan_gravity;
        self.gravity_scale = count
            .iter()
            .map(|&c| if c == 0 { orphan } else { 1.0 })
            .collect();
        self.next_point = vec![-1; n];
        self.alpha = 1.0;
        self.alpha_target = 0.0;
    }

    pub fn node_count(&self) -> usize {
        self.x.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// The edges: sorted, deduplicated pairs `(a, b)`, `a < b`.
    pub fn edges(&self) -> &[(i32, i32)] {
        &self.edges
    }

    pub fn x(&self, i: usize) -> f64 {
        self.x[i]
    }

    pub fn y(&self, i: usize) -> f64 {
        self.y[i]
    }

    pub fn xs(&self) -> &[f64] {
        &self.x
    }

    pub fn ys(&self) -> &[f64] {
        &self.y
    }

    pub fn vx(&self, i: usize) -> f64 {
        self.vx[i]
    }

    pub fn vy(&self, i: usize) -> f64 {
        self.vy[i]
    }

    /// Moves a node (velocity 0; a pinned node keeps its pin, at the new place).
    pub fn set_position(&mut self, i: usize, x: f64, y: f64) {
        if i >= self.node_count() {
            return;
        }
        self.x[i] = x;
        self.y[i] = y;
        self.vx[i] = 0.0;
        self.vy[i] = 0.0;
        if self.fixed[i] {
            self.fx[i] = x;
            self.fy[i] = y;
        }
    }

    /// All positions at once (sizes must equal `node_count()`, else nothing happens); velocities
    /// 0, alpha and pinned nodes kept (a pinned node keeps its pin, at its new position).
    pub fn set_positions(&mut self, xs: &[f64], ys: &[f64]) {
        if xs.len() != self.x.len() || ys.len() != self.y.len() {
            return;
        }
        self.x = xs.to_vec();
        self.y = ys.to_vec();
        self.vx.fill(0.0);
        self.vy.fill(0.0);
        for i in 0..self.x.len() {
            if self.fixed[i] {
                self.fx[i] = self.x[i];
                self.fy[i] = self.y[i];
            }
        }
    }

    /// Pins node `i` at (x, y).
    pub fn fix(&mut self, i: i32, x: f64, y: f64) {
        if i < 0 || i as usize >= self.node_count() {
            return;
        }
        self.fixed[i as usize] = true;
        self.set_position(i as usize, x, y); // pinned there too
    }

    pub fn unfix(&mut self, i: i32) {
        if i >= 0 && (i as usize) < self.node_count() {
            self.fixed[i as usize] = false;
        }
    }

    pub fn is_fixed(&self, i: usize) -> bool {
        self.fixed[i]
    }

    pub fn alpha(&self) -> f64 {
        self.alpha
    }

    pub fn set_alpha(&mut self, alpha: f64) {
        self.alpha = alpha;
    }

    pub fn alpha_target(&self) -> f64 {
        self.alpha_target
    }

    pub fn set_alpha_target(&mut self, target: f64) {
        self.alpha_target = target;
    }

    /// Alpha above `alpha_min`, or a positive alpha target.
    pub fn running(&self) -> bool {
        self.alpha >= self.params.alpha_min || self.alpha_target > 0.0
    }

    /// Steps for `alpha` to cool below `alpha_min` at `alpha_decay` per step (alpha target 0):
    /// 0 when it is below already, -1 for a decay that never gets there.
    pub fn ticks_to_cool(alpha: f64, alpha_min: f64, alpha_decay: f64) -> i32 {
        if alpha.is_nan() || alpha < alpha_min {
            return 0;
        }
        if alpha_decay.is_nan()
            || alpha_decay <= 0.0
            || alpha_decay >= 1.0
            || alpha_min.is_nan()
            || alpha_min <= 0.0
        {
            return if alpha_decay >= 1.0 { 1 } else { -1 };
        }
        // tick() multiplies alpha by (1 - decay) before each step; it runs while alpha >= alpha_min.
        // Counted rather than computed with logarithms: the same rounding as tick() itself
        // (capped for absurdly slow cooling).
        let mut alpha = alpha;
        let mut ticks = 0;
        while alpha >= alpha_min && ticks < 1_000_000 {
            alpha += (0.0 - alpha) * alpha_decay;
            ticks += 1;
        }
        ticks
    }

    /// Steps until the simulation stops with the current alpha, decay and a zero alpha target
    /// (-1 with a positive target: it runs until the target is lowered).
    pub fn expected_ticks(&self) -> i32 {
        if self.alpha_target > 0.0 {
            return -1;
        }
        Self::ticks_to_cool(self.alpha, self.params.alpha_min, self.params.alpha_decay)
    }

    /// `count` steps.
    pub fn tick_n(&mut self, count: usize) {
        for _ in 0..count {
            self.tick();
        }
    }

    /// One simulation step (cools alpha first, like d3).
    pub fn tick(&mut self) {
        self.alpha += (self.alpha_target - self.alpha) * self.params.alpha_decay;
        if self.x.is_empty() {
            return;
        }
        self.apply_links();
        if self.exact {
            self.apply_charge_exact();
        } else {
            self.apply_charge();
        }
        self.apply_gravity();
        let keep = 1.0 - self.params.velocity_decay;
        for i in 0..self.x.len() {
            if self.fixed[i] {
                self.x[i] = self.fx[i];
                self.y[i] = self.fy[i];
                self.vx[i] = 0.0;
                self.vy[i] = 0.0;
                continue;
            }
            self.vx[i] *= keep;
            self.vy[i] *= keep;
            self.x[i] += self.vx[i];
            self.y[i] += self.vy[i];
        }
    }

    /// Bounding box of all nodes (empty rect at the origin without nodes).
    pub fn bounds(&self) -> Rect {
        if self.x.is_empty() {
            return Rect::default();
        }
        let (mut x0, mut y0, mut x1, mut y1) = (self.x[0], self.y[0], self.x[0], self.y[0]);
        for i in 1..self.x.len() {
            x0 = x0.min(self.x[i]);
            y0 = y0.min(self.y[i]);
            x1 = x1.max(self.x[i]);
            y1 = y1.max(self.y[i]);
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Many-body force computed exactly (O(n²)) instead of the quadtree — tests compare both.
    pub fn set_exact_repulsion(&mut self, exact: bool) {
        self.exact = exact;
    }

    fn apply_links(&mut self) {
        let alpha = self.alpha;
        let distance = self.params.link_distance;
        let scale = self.params.link_strength_scale;
        for k in 0..self.edges.len() {
            let s = self.edges[k].0 as usize;
            let t = self.edges[k].1 as usize;
            let mut x = self.x[t] + self.vx[t] - self.x[s] - self.vx[s];
            let mut y = self.y[t] + self.vy[t] - self.y[s] - self.vy[s];
            if x == 0.0 {
                x = self.jiggle();
            }
            if y == 0.0 {
                y = self.jiggle();
            }
            let mut l = (x * x + y * y).sqrt();
            l = (l - distance) / l * alpha * self.link_strength[k] * scale;
            x *= l;
            y *= l;
            let b = self.link_bias[k];
            self.vx[t] -= x * b;
            self.vy[t] -= y * b;
            self.vx[s] += x * (1.0 - b);
            self.vy[s] += y * (1.0 - b);
        }
    }

    fn apply_gravity(&mut self) {
        let g = self.params.gravity * self.alpha;
        if g == 0.0 {
            return;
        }
        for i in 0..self.x.len() {
            let gi = g * self.gravity_scale[i];
            self.vx[i] -= self.x[i] * gi;
            self.vy[i] -= self.y[i] * gi;
        }
    }

    fn build_tree(&mut self) {
        self.cells.clear();
        let b = self.bounds();
        let size = b.w.max(b.h).max(1.0) * 1.0001 + 1e-9;
        self.cells.push(Cell::new(b.x, b.y, size));
        for i in 0..self.x.len() {
            if self.x[i].is_finite() && self.y[i].is_finite() {
                self.insert(0, i as i32, 0);
            }
        }
        self.accumulate(0);
    }

    fn insert(&mut self, cell: usize, point: i32, depth: i32) {
        let p = point as usize;
        if self.cells[cell].leaf {
            let q = self.cells[cell].point;
            // An empty leaf takes the point; at the depth limit or on the same position it joins
            // q's chain.
            if q < 0
                || depth >= MAX_DEPTH
                || (self.x[q as usize] == self.x[p] && self.y[q as usize] == self.y[p])
            {
                self.next_point[p] = q;
                self.cells[cell].point = point;
                return;
            }
            // Split: the existing (coincident) points go one level down.
            self.cells[cell].leaf = false;
            self.cells[cell].point = -1;
            let child = self.child_for(cell, q);
            self.cells[child].point = q; // keeps its next_point chain
        }
        let child = self.child_for(cell, point);
        self.insert(child, point, depth + 1);
    }

    /// The child of `cell` in the quadrant of `point`, created (empty) when missing.
    fn child_for(&mut self, cell: usize, point: i32) -> usize {
        let parent = self.cells[cell];
        let half = parent.size / 2.0;
        let p = point as usize;
        let quadrant = usize::from(self.x[p] >= parent.x0 + half)
            | (usize::from(self.y[p] >= parent.y0 + half) << 1);
        if parent.child[quadrant] >= 0 {
            return parent.child[quadrant] as usize;
        }
        self.cells.push(Cell::new(
            parent.x0 + if quadrant & 1 != 0 { half } else { 0.0 },
            parent.y0 + if quadrant & 2 != 0 { half } else { 0.0 },
            half,
        ));
        let child = self.cells.len() - 1;
        self.cells[cell].child[quadrant] = child as i32;
        child
    }

    fn accumulate(&mut self, cell: usize) {
        if self.cells[cell].leaf {
            let (mut sx, mut sy) = (0.0, 0.0);
            let mut n = 0;
            let mut p = self.cells[cell].point;
            while p >= 0 {
                sx += self.x[p as usize];
                sy += self.y[p as usize];
                n += 1;
                p = self.next_point[p as usize];
            }
            let c = &mut self.cells[cell];
            c.charge = self.params.charge * f64::from(n);
            c.cx = if n > 0 { sx / f64::from(n) } else { 0.0 };
            c.cy = if n > 0 { sy / f64::from(n) } else { 0.0 };
            return;
        }
        let (mut sx, mut sy, mut weight, mut total) = (0.0, 0.0, 0.0, 0.0);
        let children = self.cells[cell].child;
        for child in children {
            if child < 0 {
                continue;
            }
            self.accumulate(child as usize);
            let c = &self.cells[child as usize];
            let w = c.charge.abs();
            sx += c.cx * w;
            sy += c.cy * w;
            weight += w;
            total += c.charge;
        }
        let c = &mut self.cells[cell];
        c.charge = total;
        c.cx = if weight > 0.0 { sx / weight } else { 0.0 };
        c.cy = if weight > 0.0 { sy / weight } else { 0.0 };
    }

    /// d3's guards for the offset (dx, dy), of squared length `l`, between two charges: a zero
    /// coordinate gets a tiny random one, an `l` below distance_min² becomes
    /// sqrt(distance_min² · l).
    fn avoid_singularity(&mut self, dx: &mut f64, dy: &mut f64, l: &mut f64, d_min2: f64) {
        if *dx == 0.0 {
            *dx = self.jiggle();
            *l += *dx * *dx;
        }
        if *dy == 0.0 {
            *dy = self.jiggle();
            *l += *dy * *dy;
        }
        if *l < d_min2 {
            *l = (d_min2 * *l).sqrt();
        }
    }

    fn apply_charge(&mut self) {
        self.build_tree();
        let alpha = self.alpha;
        let theta2 = self.params.theta * self.params.theta;
        let d_min2 = self.params.distance_min * self.params.distance_min;
        let d_max2 = self.params.distance_max * self.params.distance_max;
        let charge = self.params.charge;
        for i in 0..self.x.len() {
            let xi = self.x[i];
            let yi = self.y[i];
            let (mut fx, mut fy) = (0.0, 0.0);
            self.stack.clear();
            self.stack.push(0);
            while let Some(top) = self.stack.pop() {
                let c = self.cells[top as usize];
                if c.charge == 0.0 {
                    continue;
                }
                let mut dx = c.cx - xi;
                let mut dy = c.cy - yi;
                let mut l = dx * dx + dy * dy;
                let w = c.size;
                if w * w / theta2 < l {
                    // Far enough: the whole cell acts as one charge.
                    if l < d_max2 {
                        self.avoid_singularity(&mut dx, &mut dy, &mut l, d_min2);
                        fx += dx * c.charge * alpha / l;
                        fy += dy * c.charge * alpha / l;
                    }
                    continue;
                }
                if !c.leaf {
                    for q in (0..4).rev() {
                        if c.child[q] >= 0 {
                            self.stack.push(c.child[q]);
                        }
                    }
                    continue;
                }
                // A leaf near the node (not the node alone): its points one by one (they share a
                // position).
                if l >= d_max2 || (c.point == i as i32 && self.next_point[c.point as usize] < 0) {
                    continue;
                }
                self.avoid_singularity(&mut dx, &mut dy, &mut l, d_min2);
                let f = charge * alpha / l;
                let mut p = c.point;
                while p >= 0 {
                    if p != i as i32 {
                        fx += dx * f;
                        fy += dy * f;
                    }
                    p = self.next_point[p as usize];
                }
            }
            self.vx[i] += fx;
            self.vy[i] += fy;
        }
    }

    fn apply_charge_exact(&mut self) {
        let alpha = self.alpha;
        let d_min2 = self.params.distance_min * self.params.distance_min;
        let d_max2 = self.params.distance_max * self.params.distance_max;
        let charge = self.params.charge;
        for i in 0..self.x.len() {
            let (mut fx, mut fy) = (0.0, 0.0);
            for j in 0..self.x.len() {
                if i == j {
                    continue;
                }
                let mut dx = self.x[j] - self.x[i];
                let mut dy = self.y[j] - self.y[i];
                let mut l = dx * dx + dy * dy;
                if l >= d_max2 {
                    continue;
                }
                self.avoid_singularity(&mut dx, &mut dy, &mut l, d_min2);
                fx += dx * charge * alpha / l;
                fy += dy * charge * alpha / l;
            }
            self.vx[i] += fx;
            self.vy[i] += fy;
        }
    }
}
