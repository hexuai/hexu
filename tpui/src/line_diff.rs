use std::collections::HashMap;

const MAX_MYERS_HALF_D: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineOp {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

enum MiddleStep {
    Forward {
        prev_x: usize,
        prev_y: usize,
        x0: usize,
        y0: usize,
        x: usize,
        y: usize,
    },
    Reverse {
        x: usize,
        y: usize,
        x_end: usize,
        y_end: usize,
        next_x: usize,
        next_y: usize,
    },
}

pub(crate) fn diff_line_ops<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<LineOp> {
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(old.len().max(new.len()));
    for i in 0..prefix {
        ops.push(LineOp::Equal(i, i));
    }

    let old_mid = &old[prefix..old.len() - suffix];
    let new_mid = &new[prefix..new.len() - suffix];
    if old_mid.is_empty() {
        for j in 0..new_mid.len() {
            ops.push(LineOp::Insert(prefix + j));
        }
    } else if new_mid.is_empty() {
        for i in 0..old_mid.len() {
            ops.push(LineOp::Delete(prefix + i));
        }
    } else {
        let mut ids: HashMap<&'a str, u32> = HashMap::with_capacity(old_mid.len() + new_mid.len());
        let mut intern = |line: &'a str| -> u32 {
            let next = ids.len() as u32;
            *ids.entry(line).or_insert(next)
        };
        let a: Vec<u32> = old_mid.iter().map(|&l| intern(l)).collect();
        let b: Vec<u32> = new_mid.iter().map(|&l| intern(l)).collect();
        let mut vf = Vec::new();
        let mut vb = Vec::new();
        myers_rec(&a, &b, prefix, prefix, &mut vf, &mut vb, &mut ops);
    }

    let old_suf = old.len() - suffix;
    let new_suf = new.len() - suffix;
    for k in 0..suffix {
        ops.push(LineOp::Equal(old_suf + k, new_suf + k));
    }
    normalize_line_ops(&mut ops);
    ops
}

fn myers_rec(
    a: &[u32],
    b: &[u32],
    a_off: usize,
    b_off: usize,
    vf: &mut Vec<isize>,
    vb: &mut Vec<isize>,
    ops: &mut Vec<LineOp>,
) {
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix
        && suffix < b.len() - prefix
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }
    for i in 0..prefix {
        ops.push(LineOp::Equal(a_off + i, b_off + i));
    }

    let a_mid = &a[prefix..a.len() - suffix];
    let b_mid = &b[prefix..b.len() - suffix];
    let a_mid_off = a_off + prefix;
    let b_mid_off = b_off + prefix;

    if a_mid.is_empty() {
        for j in 0..b_mid.len() {
            ops.push(LineOp::Insert(b_mid_off + j));
        }
    } else if b_mid.is_empty() {
        for i in 0..a_mid.len() {
            ops.push(LineOp::Delete(a_mid_off + i));
        }
    } else if let Some(step) = find_middle_snake(a_mid, b_mid, vf, vb) {
        match step {
            MiddleStep::Forward {
                prev_x,
                prev_y,
                x0,
                y0,
                x,
                y,
            } => {
                myers_rec(
                    &a_mid[..prev_x],
                    &b_mid[..prev_y],
                    a_mid_off,
                    b_mid_off,
                    vf,
                    vb,
                    ops,
                );
                if x0 > prev_x {
                    ops.push(LineOp::Delete(a_mid_off + prev_x));
                } else {
                    ops.push(LineOp::Insert(b_mid_off + prev_y));
                }
                for k in 0..(x - x0) {
                    ops.push(LineOp::Equal(a_mid_off + x0 + k, b_mid_off + y0 + k));
                }
                myers_rec(
                    &a_mid[x..],
                    &b_mid[y..],
                    a_mid_off + x,
                    b_mid_off + y,
                    vf,
                    vb,
                    ops,
                );
            }
            MiddleStep::Reverse {
                x,
                y,
                x_end,
                y_end,
                next_x,
                next_y,
            } => {
                myers_rec(&a_mid[..x], &b_mid[..y], a_mid_off, b_mid_off, vf, vb, ops);
                for k in 0..(x_end - x) {
                    ops.push(LineOp::Equal(a_mid_off + x + k, b_mid_off + y + k));
                }
                if next_x > x_end {
                    ops.push(LineOp::Delete(a_mid_off + x_end));
                } else {
                    ops.push(LineOp::Insert(b_mid_off + y_end));
                }
                myers_rec(
                    &a_mid[next_x..],
                    &b_mid[next_y..],
                    a_mid_off + next_x,
                    b_mid_off + next_y,
                    vf,
                    vb,
                    ops,
                );
            }
        }
    } else {
        for i in 0..a_mid.len() {
            ops.push(LineOp::Delete(a_mid_off + i));
        }
        for j in 0..b_mid.len() {
            ops.push(LineOp::Insert(b_mid_off + j));
        }
    }

    let a_suf = a_off + a.len() - suffix;
    let b_suf = b_off + b.len() - suffix;
    for k in 0..suffix {
        ops.push(LineOp::Equal(a_suf + k, b_suf + k));
    }
}

/// Linear-space Myers middle-snake search. Caller trims common prefix/suffix, so `a[0] != b[0]`
/// and `a[n - 1] != b[m - 1]`. Every stored diagonal coordinate stays within `[0..=n] x [0..=m]`.
fn find_middle_snake(
    a: &[u32],
    b: &[u32],
    vf: &mut Vec<isize>,
    vb: &mut Vec<isize>,
) -> Option<MiddleStep> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let delta = n - m;
    let odd = (delta & 1) != 0;
    let max_d = a
        .len()
        .saturating_add(b.len())
        .div_ceil(2)
        .min(MAX_MYERS_HALF_D) as isize;
    let off = max_d + 1;
    let needed = (2 * max_d + 3) as usize;
    if vf.len() < needed {
        vf.resize(needed, -1);
    }
    if vb.len() < needed {
        vb.resize(needed, n + 1);
    }

    vf[off as usize] = 0;
    vb[off as usize] = n;

    for d in 1..=max_d {
        let mut k = -d;
        while k <= d {
            let down = (k < d)
                .then(|| vf[(k + 1 + off) as usize])
                .filter(|&px| px >= 0 && px - k <= m);
            let right = (k > -d)
                .then(|| vf[(k - 1 + off) as usize])
                .filter(|&px| px >= 0 && px < n);
            let (prev_x, x0) = match (right, down) {
                (Some(rx), Some(dx)) => {
                    if rx + 1 >= dx {
                        (rx, rx + 1)
                    } else {
                        (dx, dx)
                    }
                }
                (Some(rx), None) => (rx, rx + 1),
                (None, Some(dx)) => (dx, dx),
                (None, None) => {
                    vf[(k + off) as usize] = -1;
                    k += 2;
                    continue;
                }
            };
            let y0 = x0 - k;
            let prev_y = if x0 == prev_x { y0 - 1 } else { y0 };
            let mut x = x0;
            let mut y = y0;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            vf[(k + off) as usize] = x;

            if odd {
                let c = k - delta;
                if c >= -(d - 1) && c <= d - 1 {
                    let xr = vb[(c + off) as usize];
                    if xr <= n && x >= xr {
                        return Some(MiddleStep::Forward {
                            prev_x: prev_x as usize,
                            prev_y: prev_y as usize,
                            x0: x0 as usize,
                            y0: y0 as usize,
                            x: x as usize,
                            y: y as usize,
                        });
                    }
                }
            }
            k += 2;
        }

        let mut c = -d;
        while c <= d {
            let k = delta + c;
            let left = (c < d)
                .then(|| vb[(c + 1 + off) as usize])
                .filter(|&nx| nx <= n && nx > 0);
            let up = (c > -d)
                .then(|| vb[(c - 1 + off) as usize])
                .filter(|&nx| nx <= n && nx - k >= 0);
            let (next_x, x_end) = match (left, up) {
                (Some(lx), Some(ux)) => {
                    if lx - 1 <= ux {
                        (lx, lx - 1)
                    } else {
                        (ux, ux)
                    }
                }
                (Some(lx), None) => (lx, lx - 1),
                (None, Some(ux)) => (ux, ux),
                (None, None) => {
                    vb[(c + off) as usize] = n + 1;
                    c += 2;
                    continue;
                }
            };
            let y_end = x_end - k;
            let next_y = if x_end == next_x { y_end + 1 } else { y_end };
            let mut x = x_end;
            let mut y = y_end;
            while x > 0 && y > 0 && a[(x - 1) as usize] == b[(y - 1) as usize] {
                x -= 1;
                y -= 1;
            }
            vb[(c + off) as usize] = x;

            if !odd && k >= -d && k <= d {
                let xf = vf[(k + off) as usize];
                if xf >= 0 && xf >= x {
                    return Some(MiddleStep::Reverse {
                        x: x as usize,
                        y: y as usize,
                        x_end: x_end as usize,
                        y_end: y_end as usize,
                        next_x: next_x as usize,
                        next_y: next_y as usize,
                    });
                }
            }
            c += 2;
        }
    }
    None
}

/// Keeps removals before additions inside each contiguous edit block, matching `diff -u`.
fn normalize_line_ops(ops: &mut [LineOp]) {
    let mut i = 0;
    while i < ops.len() {
        if matches!(ops[i], LineOp::Equal(_, _)) {
            i += 1;
            continue;
        }
        let start = i;
        while i < ops.len() && !matches!(ops[i], LineOp::Equal(_, _)) {
            i += 1;
        }
        ops[start..i].sort_by_key(|op| match op {
            LineOp::Delete(_) => 0u8,
            LineOp::Insert(_) => 1u8,
            LineOp::Equal(_, _) => 2u8,
        });
    }
}

fn myers_count_rec(
    a: &[u32],
    b: &[u32],
    vf: &mut Vec<isize>,
    vb: &mut Vec<isize>,
    added: &mut usize,
    removed: &mut usize,
) {
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix
        && suffix < b.len() - prefix
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let a_mid = &a[prefix..a.len() - suffix];
    let b_mid = &b[prefix..b.len() - suffix];

    if a_mid.is_empty() {
        *added += b_mid.len();
    } else if b_mid.is_empty() {
        *removed += a_mid.len();
    } else if let Some(step) = find_middle_snake(a_mid, b_mid, vf, vb) {
        match step {
            MiddleStep::Forward {
                prev_x,
                prev_y,
                x0,
                x,
                y,
                ..
            } => {
                myers_count_rec(&a_mid[..prev_x], &b_mid[..prev_y], vf, vb, added, removed);
                if x0 > prev_x {
                    *removed += 1;
                } else {
                    *added += 1;
                }
                myers_count_rec(&a_mid[x..], &b_mid[y..], vf, vb, added, removed);
            }
            MiddleStep::Reverse {
                x,
                y,
                x_end,
                next_x,
                next_y,
                ..
            } => {
                myers_count_rec(&a_mid[..x], &b_mid[..y], vf, vb, added, removed);
                if next_x > x_end {
                    *removed += 1;
                } else {
                    *added += 1;
                }
                myers_count_rec(&a_mid[next_x..], &b_mid[next_y..], vf, vb, added, removed);
            }
        }
    } else {
        *removed += a_mid.len();
        *added += b_mid.len();
    }
}

/// Counts additions and deletions between two versions of a file.
pub(crate) fn unified_diff_stats(old: &str, new: &str) -> (usize, usize) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_mid = &old_lines[prefix..old_lines.len() - suffix];
    let new_mid = &new_lines[prefix..new_lines.len() - suffix];
    if old_mid.is_empty() {
        return (new_mid.len(), 0);
    }
    if new_mid.is_empty() {
        return (0, old_mid.len());
    }
    let mut ids: HashMap<&str, u32> = HashMap::with_capacity(old_mid.len() + new_mid.len());
    let mut intern = |line| -> u32 {
        let next = ids.len() as u32;
        *ids.entry(line).or_insert(next)
    };
    let a: Vec<u32> = old_mid.iter().map(|&l| intern(l)).collect();
    let b: Vec<u32> = new_mid.iter().map(|&l| intern(l)).collect();
    let mut vf = Vec::new();
    let mut vb = Vec::new();
    let (mut added, mut removed) = (0, 0);
    myers_count_rec(&a, &b, &mut vf, &mut vb, &mut added, &mut removed);
    (added, removed)
}
