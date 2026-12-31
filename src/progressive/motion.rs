//! Find one displacement, then verify every pixel of each moved tile
//! against the source material used for the last queued image.
use super::{RfxRectangle, MAX_REFERENCE_BYTES, MAX_REGION_CLIPPING_WORK, TILE, TILE_DIM};
use ironrdp_egfx::pdu::{Point, SurfaceToSurfacePdu};
use ironrdp_pdu::geometry::ExclusiveRectangle;
use std::collections::HashMap;

const NEAR: usize = 256;
const MAX_SHIFT: usize = 512;
const MAX_COPIES: usize = 64;

#[derive(Hash, PartialEq, Eq)]
enum Row<'a> {
    Exact(&'a [u8]),
    Pattern(u64),
}

// ScreenCaptureKit can round glyph edges differently after a move on a
// scaled display. Vote on the pattern of light/dark pixels for high-contrast
// rows. This only nominates a shift, never authorizes a copy by itself.
fn row_key(line: &[u8]) -> Row<'_> {
    let mut mask = 0u64;
    for p in line.as_chunks::<4>().0 {
        let luma = u16::from(p[0]) + 2 * u16::from(p[1]) + u16::from(p[2]);
        mask = (mask << 1) | u64::from(luma >= 512);
    }
    if mask == 0 || mask.count_ones() as usize == line.len() / 4 {
        Row::Exact(line)
    } else {
        Row::Pattern(mask)
    }
}

// Each 64-pixel column has its own row index. Split only large searches,
// then rank shifts once across all columns. Leave room for capture and
// the compositor. Tile workers start after this pass finishes.
fn search_workers(columns: usize, rows: usize, cpus: usize) -> usize {
    (columns * rows / 8192)
        .min(columns)
        .min(cpus.saturating_sub(4))
        .clamp(1, 6)
}

fn vote(stride: usize, old: &[u8], new: &[u8], columns: &[usize]) -> [usize; 2 * MAX_SHIFT + 1] {
    let mut votes = [0usize; 2 * MAX_SHIFT + 1];
    let mut rows = HashMap::new();
    for &i in columns {
        rows.clear();
        let x = i * TILE * 4;
        let end = (x + TILE * 4).min(stride);
        let mut source = old
            .chunks_exact(stride)
            .map(|line| &line[x..end])
            .enumerate()
            .peekable();
        while let Some((y, key)) = source.next() {
            // A run of identical lines makes both the pixels and their
            // light/dark pattern ambiguous. Index the run just once.
            let mut position = y;
            while source.next_if(|(_, next)| *next == key).is_some() {
                position = usize::MAX;
            }
            let mut index = |key| {
                rows.entry(key)
                    .and_modify(|pos| *pos = usize::MAX)
                    .or_insert(position);
            };
            index(Row::Exact(key));
            if old.len() <= MAX_REFERENCE_BYTES {
                if let pattern @ Row::Pattern(_) = row_key(key) {
                    index(pattern);
                }
            }
        }
        for (y, line) in new.chunks_exact(stride).enumerate().step_by(4) {
            let key = &line[x..end];
            // An exact match here either points to this row or is
            // ambiguous. Neither outcome contributes a displacement.
            if key == &old[y * stride + x..y * stride + end] {
                continue;
            }
            let Some(&from) = rows.get(&Row::Exact(key)).or_else(|| {
                // A uniform row would repeat the exact lookup that just missed.
                if old.len() <= MAX_REFERENCE_BYTES {
                    if let pattern @ Row::Pattern(_) = row_key(key) {
                        return rows.get(&pattern);
                    }
                }
                None
            }) else {
                continue;
            };
            if from != y && from.abs_diff(y) <= MAX_SHIFT {
                votes[from + MAX_SHIFT - y] += 1;
            }
        }
    }
    votes
}

pub(super) fn displacement(
    stride: usize,
    old: &[u8],
    new: &[u8],
    dirty: &[RfxRectangle],
) -> Option<(i32, bool)> {
    // Only sample columns with enough vertical damage. Repeated lines (blank
    // rows, borders etc.) cannot distinguish offsets and get no vote.
    let mut columns = vec![0usize; (stride / 4).div_ceil(TILE)];
    for r in dirty {
        for x in (r.x..r.x + r.width).step_by(TILE) {
            columns[usize::from(x) / TILE] += usize::from(r.height);
        }
    }
    let mut count = 0;
    for i in 0..columns.len() {
        if columns[i] >= 2 * TILE {
            columns[count] = i;
            count += 1;
        }
    }
    columns.truncate(count);
    if columns.is_empty() {
        return None;
    }
    let workers = search_workers(count, old.len() / stride, *super::CPUS);
    let votes = if workers == 1 {
        vote(stride, old, new, &columns)
    } else {
        // A worker failure can only cost us a copy opportunity. The
        // unmodified dirty rectangles still cover every changed pixel.
        let parts = super::parallel_chunks(&columns, workers, true, |part| {
            Ok(vote(stride, old, new, part))
        })
        .ok()?;
        let mut votes = [0; 2 * MAX_SHIFT + 1];
        for part in parts {
            for (total, n) in votes.iter_mut().zip(part) {
                *total += n;
            }
        }
        votes
    };
    // A delayed frame can skip more than 256 rows. Keep the original
    // short-scroll decision independent of repeated patterns farther away.
    let short = &votes[MAX_SHIFT - NEAR..=MAX_SHIFT + NEAR];
    let near = nearby(stride, old, new, dirty, short);
    if old.len() > MAX_REFERENCE_BYTES || old.len() / stride <= NEAR {
        return near;
    }
    let mut best = (0, 0i32);
    let mut second = 0;
    for (i, &count) in votes.iter().enumerate() {
        if i.abs_diff(MAX_SHIFT) <= NEAR {
            continue;
        }
        if count > best.0 {
            second = best.0;
            best = (count, i as i32 - MAX_SHIFT as i32);
        } else {
            second = second.max(count);
        }
    }
    let (score, dy) = best;
    if score < 16 || score <= 2 * second || short.iter().any(|&n| n > 2 * score) {
        return near;
    }
    // Row votes nominate a shift, but identical labels may make a shorter
    // move cheaper. Use the verified tile area and favour the near result
    // unless the long shift covers substantially more of the damage.
    let wide = covered_pixels(stride, old, new, dirty, dy);
    if wide < 4 * (TILE * TILE) as u64 || wide * 4 < super::area(dirty) {
        return near;
    }
    if let Some((shift, _)) = near {
        if wide * 4 <= covered_pixels(stride, old, new, dirty, shift) * 5 {
            return near;
        }
    }
    tracing::trace!(score, dy, wide, "Progressive long scroll verified");
    Some((dy, near.is_some()))
}

fn nearby(
    stride: usize,
    old: &[u8],
    new: &[u8],
    dirty: &[RfxRectangle],
    votes: &[usize],
) -> Option<(i32, bool)> {
    let score = *votes.iter().max()?;
    if score >= 4 {
        let mut contenders = votes
            .iter()
            .enumerate()
            .filter(|(_, n)| 2 * **n >= score)
            .map(|(i, _)| i as i32 - NEAR as i32);
        let first = contenders.next()?;
        let Some(second) = contenders.next() else {
            return Some((first, false));
        };
        // Repeated text and scaled edges can yield competing row shifts.
        // Only resolve strong, bounded contests by actual tile coverage.
        if score >= 16 && old.len() <= MAX_REFERENCE_BYTES {
            let third = contenders.next();
            if contenders.next().is_none() {
                let mut ranked = [(0u64, 0i32); 3];
                for (slot, dy) in ranked
                    .iter_mut()
                    .zip([Some(first), Some(second), third].into_iter().flatten())
                {
                    *slot = (covered_pixels(stride, old, new, dirty, dy), dy);
                }
                ranked.sort_unstable();
                let (area, dy) = ranked[2];
                if area * 2 > super::area(dirty) && area * 2 > ranked[1].0 * 3 {
                    tracing::trace!(
                        score,
                        dy,
                        area,
                        "Progressive scroll resolved by tile coverage"
                    );
                    return Some((dy, true));
                }
            }
        }
    }
    tracing::trace!(score, "Progressive scroll has no clear shift");
    None
}

fn covered_pixels(stride: usize, old: &[u8], new: &[u8], dirty: &[RfxRectangle], dy: i32) -> u64 {
    let mut area = 0;
    for r in dirty {
        for y in (r.y..r.y + r.height).step_by(TILE) {
            let h = (r.y + r.height - y).min(TILE_DIM);
            let sy = i32::from(y) + dy;
            if sy < 0 || sy + i32::from(h) > (old.len() / stride) as i32 {
                continue;
            }
            for x in (r.x..r.x + r.width).step_by(TILE) {
                let w = (r.x + r.width - x).min(TILE_DIM);
                let column = usize::from(x) * 4;
                if matches_tile(
                    old,
                    new,
                    stride,
                    sy as usize * stride + column,
                    usize::from(y) * stride + column,
                    usize::from(w),
                    usize::from(h),
                ) {
                    area += u64::from(w) * u64::from(h);
                }
            }
        }
    }
    area
}

// A single large change (e.g. a caret), a flat colour change or widespread
// noise must still cause a fresh bitmap. Allow at most half a level of mean
// absolute RGB error, with differences above one limited to existing edges.
fn matches_tile(
    old: &[u8],
    new: &[u8],
    stride: usize,
    src: usize,
    dst: usize,
    w: usize,
    h: usize,
) -> bool {
    let mut error = 0usize;
    let mut changed = 0;
    let mut at_edge = false;
    let budget = w * h * 3 / 2;
    for row in 0..h {
        let a = src + row * stride;
        let b = dst + row * stride;
        if old[a..a + w * 4] == new[b..b + w * 4] {
            continue;
        }
        if old.len() > MAX_REFERENCE_BYTES {
            return false;
        }
        for x in (0..w * 4).step_by(4) {
            let i = a + x;
            let j = b + x;
            let p = &old[i..i + 4];
            let q = &new[j..j + 4];
            if p == q {
                continue;
            }
            let diff = [
                p[0].abs_diff(q[0]),
                p[1].abs_diff(q[1]),
                p[2].abs_diff(q[2]),
            ];
            let peak = diff[0].max(diff[1]).max(diff[2]);
            error += diff.into_iter().map(usize::from).sum::<usize>();
            if p[3] != q[3] || peak > 12 || error > budget {
                return false;
            }
            if peak > 1 || !at_edge {
                let contrast = 5 * (peak - 1).max(1);
                let edge = |k: usize| (0..3).any(|c| p[c].abs_diff(old[k + c]) >= contrast);
                let nearby = i % stride >= 4 && edge(i - 4)
                    || i % stride + 4 < stride && edge(i + 4)
                    || i >= stride && edge(i - stride)
                    || i + stride < old.len() && edge(i + stride);
                if peak > 1 && !nearby {
                    return false;
                }
                at_edge |= nearby;
            }
            changed += 1;
        }
    }
    // A few isolated edits are cheaper and safer to paint explicitly.
    changed == 0 || (at_edge && changed >= 16)
}

fn append(runs: &mut Vec<RfxRectangle>, x: u16, y: u16, width: u16, height: u16) {
    if let Some(last) = runs.last_mut() {
        if last.y == y && last.x + last.width == x {
            last.width += width;
            return;
        }
    }
    runs.push(RfxRectangle {
        x,
        y,
        width,
        height,
    });
}

// A residual run spans exactly one tile row. Its top or bottom can be
// identical to the current view, or recoverable from the scroll source.
// Keep a single contiguous paint interval, so no tile is encoded twice.
fn trim_run(
    r: &mut RfxRectangle,
    dy: i32,
    stride: usize,
    old: &[u8],
    new: &[u8],
    moves: &mut Vec<RfxRectangle>,
) {
    let end = r.y + r.height;
    let height = (old.len() / stride) as i32;
    let x = usize::from(r.x) * 4;
    let len = usize::from(r.width) * 4;
    // First leave stationary edges alone. A fixed header or footer can
    // share the same tile row as text that moved with the rest of the page.
    let changed = |start: u16, limit: u16, delta: i32| {
        let different = |&y: &u16| {
            let sy = i32::from(y) + delta;
            if !(0..height).contains(&sy) {
                return true;
            }
            let a = sy as usize * stride + x;
            let b = usize::from(y) * stride + x;
            old[a..a + len] != new[b..b + len]
        };
        let first = (start..limit).find(different)?;
        let last = (first..limit).rfind(different).unwrap_or(first);
        Some((first, last + 1))
    };
    let Some((top, bottom)) = changed(r.y, end, 0) else {
        r.height = 0;
        return;
    };
    r.y = top;
    r.height = bottom - top;
    if moves.len() == MAX_COPIES {
        return;
    }
    let remaining = changed(top, bottom, dy);
    if remaining.is_some_and(|(first, last)| last - first + 8 > r.height) {
        return;
    }
    let y = i32::from(top).max(-dy);
    let limit = i32::from(bottom).min(height - dy);
    if y < limit {
        moves.push(RfxRectangle {
            y: y as u16,
            height: (limit - y) as u16,
            x: r.x,
            width: r.width,
        });
        let (first, last) = remaining.unwrap_or((top, top));
        r.y = first;
        r.height = last - first;
    }
}

pub(super) enum Shift {
    Scroll(i32),
    Exact { dx: i32, dy: i32 },
    Saved,
}

// Repeated lines cannot identify a scroll by themselves. Accumulate
// matching offsets across the image instead. Sample at most 64 dirty
// tiles, then require exact pixels on every tile we propose to copy.
pub(super) fn translation(
    stride: usize,
    old: &[u8],
    new: &[u8],
    dirty: &[RfxRectangle],
) -> Option<Shift> {
    const LIMIT: usize = 128;
    let width = stride / 4;
    let height = old.len() / stride;
    let mut horizontal = [0u16; LIMIT * 2 + 1];
    let mut vertical = [0u16; LIMIT * 2 + 1];
    let tiles = dirty
        .iter()
        .map(|r| usize::from(r.width.div_ceil(TILE_DIM)) * usize::from(r.height.div_ceil(TILE_DIM)))
        .sum::<usize>();
    let step = tiles.div_ceil(64).max(1);
    let mut index = 0usize;
    for r in dirty {
        for y in (r.y..r.y + r.height).step_by(TILE) {
            let h = usize::from((r.y + r.height - y).min(TILE_DIM));
            for x in (r.x..r.x + r.width).step_by(TILE) {
                index += 1;
                if !(index - 1).is_multiple_of(step) {
                    continue;
                }
                let w = usize::from((r.x + r.width - x).min(TILE_DIM));
                if w < 16 || h < 8 {
                    continue;
                }
                let x = usize::from(x);
                // Vary the phase across samples so that regular bands do
                // not always tie with a neighbouring displacement.
                let phase = (index - 1) / step * 17;
                for offset in [0, h / 3, 2 * h / 3] {
                    let row = usize::from(y) + (phase + offset) % h;
                    let at = row * stride;
                    let line = &old[at..at + stride];
                    let sample = &new[at + 4 * x..at + 4 * (x + w)];
                    if sample == &line[4 * x..4 * (x + w)] {
                        continue;
                    }
                    for sx in x.saturating_sub(LIMIT)..=(x + LIMIT).min(width - w) {
                        if line[4 * sx..4 * sx + 4 * w] == *sample {
                            horizontal[sx + LIMIT - x] += 1;
                        }
                    }
                    for sy in row.saturating_sub(LIMIT)..=(row + LIMIT).min(height - 1) {
                        let start = sy * stride + 4 * x;
                        if old[start..start + 4 * w] == *sample {
                            vertical[sy + LIMIT - row] += 1;
                        }
                    }
                }
            }
        }
    }
    let winner = |votes: &[u16]| {
        votes
            .iter()
            .enumerate()
            .map(|(i, &n)| (n, i as i32 - LIMIT as i32))
            .max_by_key(|&(n, d)| (n, -d.abs()))
            .unwrap()
    };
    let (x, dx) = winner(&horizontal);
    let (y, dy) = winner(&vertical);
    if x.max(y) < 4 {
        return None;
    }
    Some(if x > y {
        Shift::Exact { dx, dy: 0 }
    } else {
        Shift::Exact { dx: 0, dy }
    })
}

// Merge touching rows without including a single extra pixel. The
// resulting spans are in left-to-right order for horizontal moves.
fn join_rows(runs: &mut Vec<RfxRectangle>) {
    runs.sort_unstable_by_key(|r| (r.x, r.width, r.y));
    runs.dedup_by(|next, prev| {
        if next.x == prev.x && next.width == prev.width && next.y == prev.y + prev.height {
            prev.height += next.height;
            true
        } else {
            false
        }
    });
}

pub(super) fn split(
    source: u16,
    surface: u16,
    width: u16,
    shift: Shift,
    old: &[u8],
    new: &[u8],
    dirty: &mut Vec<RfxRectangle>,
) -> Vec<SurfaceToSurfacePdu> {
    let stride = usize::from(width) * 4;
    let height = (old.len() / stride) as u16;
    let (dx, dy) = match shift {
        Shift::Saved => (0, 0),
        Shift::Scroll(dy) => (0, dy),
        Shift::Exact { dx, dy } => (dx, dy),
    };
    let scroll = source == surface;
    debug_assert_eq!(scroll, dx != 0 || dy != 0);
    debug_assert!(dx == 0 || dy == 0);
    let mut moves = Vec::new();
    let mut residual = Vec::new();
    let mut moved = 0;
    let mut remaining = 0u64;
    for r in dirty.iter() {
        for y in (r.y..r.y + r.height).step_by(TILE) {
            let h = (r.y + r.height - y).min(TILE_DIM);
            let sy = i32::from(y) + dy;
            for x in (r.x..r.x + r.width).step_by(TILE) {
                let w = (r.x + r.width - x).min(TILE_DIM);
                let dst = usize::from(y) * stride + usize::from(x) * 4;
                // The same bound applies to scaled edges on a saved view.
                let sx = i32::from(x) + dx;
                let matches = sx >= 0
                    && sx + i32::from(w) <= i32::from(width)
                    && sy >= 0
                    && sy + i32::from(h) <= i32::from(height)
                    && if matches!(shift, Shift::Exact { .. }) {
                        let src = sy as usize * stride + sx as usize * 4;
                        (0..usize::from(h)).all(|row| {
                            let a = src + row * stride;
                            let b = dst + row * stride;
                            let n = usize::from(w) * 4;
                            old[a..a + n] == new[b..b + n]
                        })
                    } else {
                        matches_tile(
                            old,
                            new,
                            stride,
                            sy as usize * stride + usize::from(x) * 4,
                            dst,
                            usize::from(w),
                            usize::from(h),
                        )
                    };
                if matches {
                    append(&mut moves, x, y, w, h);
                    moved += 1;
                    if moves.len() > MAX_COPIES {
                        return Vec::new();
                    }
                } else {
                    append(&mut residual, x, y, w, h);
                    remaining += 1;
                }
            }
        }
    }
    let runs = residual.len() as u64;
    tracing::trace!(
        dx,
        dy,
        moved,
        remaining,
        runs,
        copies = moves.len(),
        scroll,
        "Progressive copy candidate"
    );
    if moved < 4
        || (!matches!(shift, Shift::Scroll(_)) && 3 * moved < remaining)
        || runs * (runs + 1) / 2 + runs * remaining > MAX_REGION_CLIPPING_WORK
    {
        return Vec::new();
    }
    if dy != 0 && old.len() <= MAX_REFERENCE_BYTES {
        for r in &mut residual {
            trim_run(r, dy, stride, old, new, &mut moves);
        }
        residual.retain(|r| r.height != 0);
    }
    if scroll {
        join_rows(&mut moves);
        // For vertical moves the read order follows y. For horizontal
        // moves it follows x (already sorted), even for a tall strip
        // spanning several rows with different neighbours.
        if dy != 0 {
            moves.sort_unstable_by_key(|r| r.y);
        }
    }
    // Moving right or down must read the far end first.
    if dx < 0 || dy < 0 {
        moves.reverse();
    }
    *dirty = residual;
    moves
        .into_iter()
        .map(|r| {
            let left = (i32::from(r.x) + dx) as u16;
            let top = (i32::from(r.y) + dy) as u16;
            SurfaceToSurfacePdu {
                source_surface_id: source,
                destination_surface_id: surface,
                source_rectangle: ExclusiveRectangle {
                    left,
                    top,
                    right: left + r.width,
                    bottom: top + r.height,
                },
                destination_points: vec![Point { x: r.x, y: r.y }],
            }
        })
        .collect()
}

// After a scroll, the two edges of a tile run often include unchanged
// margins. Allow one extra tile per run for comparison only. The trimmed
// pixels must still fit the encoder's budget before trying ClearCodec.
pub(super) fn repairs(
    stride: usize,
    before: &[u8],
    after: &[u8],
    runs: &[RfxRectangle],
    copied: bool,
) -> Vec<RfxRectangle> {
    // An edge beside a scrolling pane may occupy one run per tile row.
    // Inspect up to two batches, keeping the original comparison budget
    // and requiring the final rectangles to fit one batch.
    let limit = super::MAX_LARGE_REPAIRS;
    let max_runs = if copied { 2 * limit } else { limit };
    if before.len() > MAX_REFERENCE_BYTES || runs.len() > max_runs {
        return Vec::new();
    }
    let padding = if copied {
        runs.len().min(limit) * TILE * TILE
    } else {
        0
    };
    if super::area(runs) > (super::MAX_LARGE_REPAIR_PIXELS + padding) as u64 {
        return Vec::new();
    }
    let mut trimmed: Vec<_> = runs
        .iter()
        .filter_map(|r| super::bounds(stride, before, after, r))
        .collect();
    let area = super::area(&trimmed);
    if area > super::MAX_LARGE_REPAIR_PIXELS as u64 {
        return Vec::new();
    }
    if copied && trimmed.len() > super::MAX_REPAIRS {
        join_rows(&mut trimmed);
        if trimmed.len() > limit {
            return Vec::new();
        }
        // A full-width strip can contain both scrolling text and a
        // neighbouring edge. Separate their columns before scanning rows.
        let runs = split_columns(stride, before, after, &trimmed).unwrap_or(trimmed);
        return split_edges(stride, before, after, runs);
    }
    if area > 128 * 1024 {
        return trimmed;
    }
    split_columns(stride, before, after, &trimmed)
        .filter(|pieces| super::area(pieces) * 3 <= area * 2)
        .or_else(|| {
            if area < 16384 {
                return None;
            }
            let (strips, _) = scan_strips(stride, before, after, &trimmed, false)?;
            (super::area(&strips) * 3 <= area * 2).then_some(strips)
        })
        .unwrap_or(trimmed)
}

// One complex run (for example, newly exposed text) mustn't preclude
// extracting a thin outline elsewhere. Reserve one command per remaining
// run and only spend extra commands on simple edges and corners.
fn split_edges(
    stride: usize,
    before: &[u8],
    after: &[u8],
    runs: Vec<RfxRectangle>,
) -> Vec<RfxRectangle> {
    let mut spare = super::MAX_LARGE_REPAIRS - runs.len();
    let mut pieces = Vec::with_capacity(runs.len());
    for r in runs {
        let area = u64::from(r.width) * u64::from(r.height);
        if spare > 0 && (4096..=128 * 1024).contains(&area) {
            let span = std::slice::from_ref(&r);
            if let Some((strips, _)) = scan_strips(stride, before, after, span, false) {
                // Allow all four sides of a closed outline.
                if (1..=4).contains(&strips.len())
                    && strips.len() <= spare + 1
                    && super::area(&strips) * 3 <= area * 2
                {
                    spare -= strips.len() - 1;
                    pieces.extend(strips);
                    continue;
                }
            }
        }
        pieces.push(r);
    }
    join_rows(&mut pieces);
    pieces
}

// A selection and a thin focus border can touch the same columns on
// different rows. Group changed blocks horizontally, then extend
// identical spans down the screen. Always compare against the actual
// reference after copies. Only a full overlay can opt into edge reuse.
pub(super) fn scan_strips(
    stride: usize,
    before: &[u8],
    after: &[u8],
    runs: &[RfxRectangle],
    reuse_edges: bool,
) -> Option<(Vec<RfxRectangle>, usize)> {
    let mut skipped = 0;
    // Wider spans keep a scaled border and selection within the same
    // command budget. The final bounds still trim unchanged margins.
    let block = if before.len() > super::SMALL_FRAME_BYTES {
        32
    } else {
        16
    };
    let mut strips: Vec<RfxRectangle> = Vec::new();
    for r in runs {
        let left = usize::from(r.x);
        let right = left + usize::from(r.width);
        for y in r.y..r.y + r.height {
            let row = usize::from(y) * stride;
            let region = row + left * 4..row + right * 4;
            if before[region.clone()] == after[region] {
                continue;
            }
            let mut span = None;
            let mut emit = |(x, end): (usize, usize)| {
                let x = x as u16;
                let width = end as u16 - x;
                if let Some(s) = strips
                    .iter_mut()
                    .rev()
                    .find(|s| s.x == x && s.width == width && s.y + s.height == y)
                {
                    s.height += 1;
                } else if strips.len() < super::MAX_REPAIRS {
                    strips.push(RfxRectangle {
                        x,
                        y,
                        width,
                        height: 1,
                    });
                } else {
                    return None;
                }
                Some(())
            };
            for x in (left..right).step_by(block) {
                let end = right.min(x + block);
                let range = row + 4 * x..row + 4 * end;
                if before[range.clone()] == after[range.clone()] {
                    continue;
                }
                if reuse_edges {
                    if let Some(changed) = rounded_edges(before, after, stride, range) {
                        skipped += changed;
                        continue;
                    }
                }
                // Keep a single blank block between glyphs in the same strip.
                if let Some((start, last)) = span {
                    if x - last < 2 * block {
                        span = Some((start, end));
                        continue;
                    }
                    emit((start, last))?;
                }
                span = Some((x, end));
            }
            if let Some(pair) = span {
                emit(pair)?;
            }
        }
    }
    let strips = strips
        .iter()
        .map(|r| super::bounds(stride, before, after, r))
        .collect::<Option<_>>()?;
    Some((strips, skipped))
}

// A capture can round already drawn text in thousands of places at once.
// Require every differing pixel in the block to be at an existing edge.
// Any larger change, flat colour change or alpha change sends the block.
fn rounded_edges(
    old: &[u8],
    new: &[u8],
    stride: usize,
    range: std::ops::Range<usize>,
) -> Option<usize> {
    let mut count = 0;
    for i in range.step_by(4) {
        let p = &old[i..i + 4];
        let q = &new[i..i + 4];
        if p == q {
            continue;
        }
        if p[3] != q[3] || (0..3).any(|c| p[c].abs_diff(q[c]) > 1) {
            return None;
        }
        let edge = |k: usize| (0..3).any(|c| p[c].abs_diff(old[k + c]) >= 5);
        if !(i % stride >= 4 && edge(i - 4)
            || i % stride + 4 < stride && edge(i + 4)
            || i >= stride && edge(i - stride)
            || i + stride < old.len() && edge(i + stride))
        {
            return None;
        }
        count += 1;
    }
    Some(count)
}

// A narrow focus border can extend a text repair across an otherwise
// unchanged pane. Separate groups of changed columns, then trim each
// group vertically. The reference here already includes all ordered copies.
fn split_columns(
    stride: usize,
    before: &[u8],
    after: &[u8],
    trimmed: &[RfxRectangle],
) -> Option<Vec<RfxRectangle>> {
    if trimmed.len() >= super::MAX_REPAIRS || super::area(trimmed) < 4096 {
        return None;
    }
    let mut pieces = Vec::with_capacity(trimmed.len());
    for r in trimmed {
        if r.width < 48 || r.height < 8 || u32::from(r.width) * u32::from(r.height) < 4096 {
            pieces.push(r.clone());
            continue;
        }
        let mut columns = vec![false; usize::from(r.width)];
        for y in r.y..r.y + r.height {
            let start = usize::from(y) * stride + usize::from(r.x) * 4;
            let row = start..start + columns.len() * 4;
            let old = before[row.clone()].as_chunks::<4>().0;
            let new = after[row].as_chunks::<4>().0;
            for ((dirty, a), b) in columns.iter_mut().zip(old).zip(new) {
                *dirty |= a != b;
            }
        }
        // Both outer columns changed by construction. Keep gaps shorter
        // than six pixels within a group to avoid a command per glyph.
        let mut left = r.x;
        let mut last = r.x;
        for (i, dirty) in columns.iter().enumerate() {
            if !dirty {
                continue;
            }
            let x = r.x + i as u16;
            if x - last > 6 {
                let strip = RfxRectangle {
                    x: left,
                    width: last + 1 - left,
                    ..*r
                };
                pieces.push(super::bounds(stride, before, after, &strip)?);
                if pieces.len() >= super::MAX_REPAIRS {
                    return None;
                }
                left = x;
            }
            last = x;
        }
        if left == r.x {
            pieces.push(r.clone());
        } else {
            let strip = RfxRectangle {
                x: left,
                width: last + 1 - left,
                ..*r
            };
            pieces.push(super::bounds(stride, before, after, &strip)?);
        }
    }
    (pieces.len() <= super::MAX_REPAIRS).then_some(pieces)
}

// A vertically trimmed copy can include the entire area about to be
// repainted. With a pristine source, verify every copied row outside
// those repairs. Leave partial overlaps and rounded pixels to reference().
pub(super) fn exact_repairs(
    stride: usize,
    old: &[u8],
    new: &[u8],
    source: &[u8],
    copies: &[SurfaceToSurfacePdu],
    residual: &[RfxRectangle],
) -> Option<Vec<RfxRectangle>> {
    if new.len() > MAX_REFERENCE_BYTES {
        return None;
    }
    let mut overlaps = [None; 2 * super::MAX_LARGE_REPAIRS];
    for c in copies {
        let r = &c.source_rectangle;
        let p = &c.destination_points[0];
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let mut skip = 0..0;
        for (i, q) in residual.iter().enumerate() {
            if q.x < p.x + w && p.x < q.x + q.width && q.y < p.y + h && p.y < q.y + q.height {
                if residual.len() > overlaps.len()
                    || !skip.is_empty()
                    || q.x != p.x
                    || q.width != w
                    || q.y < p.y
                    || q.y + q.height > p.y + h
                {
                    return None;
                }
                skip = q.y - p.y..q.y - p.y + q.height;
                if overlaps[i].replace((r.top + skip.start, r.left)).is_some() {
                    return None;
                }
            }
        }
        let n = usize::from(w) * 4;
        for row in (0..skip.start).chain(skip.end..h) {
            let a = usize::from(r.top + row) * stride + usize::from(r.left) * 4;
            let b = usize::from(p.y + row) * stride + usize::from(p.x) * 4;
            if source[a..a + n] != new[b..b + n] {
                return None;
            }
        }
    }
    if overlaps.iter().all(Option::is_none) {
        return Some(repairs(stride, old, new, residual, true));
    }
    if super::area(residual) > 128 * 1024 {
        return None;
    }
    // The repair planner only compares pixels inside these runs. Preserve
    // the desktop stride and block size but populate just those pixels.
    let mut view = vec![0; old.len()];
    for (i, q) in residual.iter().enumerate() {
        let (src, top, left) = overlaps[i].map_or((old, q.y, q.x), |(y, x)| (source, y, x));
        let n = usize::from(q.width) * 4;
        for row in 0..q.height {
            let a = usize::from(top + row) * stride + usize::from(left) * 4;
            let b = usize::from(q.y + row) * stride + usize::from(q.x) * 4;
            view[b..b + n].copy_from_slice(&src[a..a + n]);
        }
    }
    Some(repairs(stride, &view, new, residual, true))
}

pub(crate) fn after_copies(
    stride: usize,
    old: &[u8],
    copy_source: &[u8],
    copies: &[SurfaceToSurfacePdu],
) -> Vec<u8> {
    let mut pixels = old.to_vec();
    for c in copies {
        let r = &c.source_rectangle;
        let p = &c.destination_points[0];
        let n = usize::from(r.right - r.left) * 4;
        for row in 0..r.bottom - r.top {
            let src = usize::from(r.top + row) * stride + usize::from(r.left) * 4;
            let dst = usize::from(p.y + row) * stride + usize::from(p.x) * 4;
            pixels[dst..dst + n].copy_from_slice(&copy_source[src..src + n]);
        }
    }
    pixels
}

// Keep the original pre-codec samples of the pixels copied on the client.
// Comparing the next scroll only with the newest capture would allow a
// sequence of tiny changes to accumulate without bound. Untouched tiles
// also keep their origins across unrelated updates (e.g. a blinking caret).
pub(super) fn reference(
    stride: usize,
    old: &[u8],
    new: &[u8],
    copy_source: &[u8],
    copies: &[SurfaceToSurfacePdu],
    residual: &[RfxRectangle],
) -> (Option<Vec<u8>>, Vec<RfxRectangle>) {
    if old.len() > MAX_REFERENCE_BYTES
        || matches!(residual, [r] if usize::from(r.width) * usize::from(r.height) * 4 == new.len())
    {
        return (None, Vec::new());
    }
    let mut pixels = after_copies(stride, old, copy_source, copies);
    // A trimmed scroll copy may overlap a repair. Comparing to the old
    // desktop here would miss a stationary pixel overwritten by that copy.
    let bounds = repairs(stride, &pixels, new, residual, !copies.is_empty());
    for r in residual {
        for row in r.y..r.y + r.height {
            let start = usize::from(row) * stride + usize::from(r.x) * 4;
            let range = start..start + usize::from(r.width) * 4;
            pixels[range.clone()].copy_from_slice(&new[range]);
        }
    }
    ((pixels != new).then_some(pixels), bounds)
}

#[cfg(test)]
mod tests {
    use crate::progressive::{encode_update, Motion};
    use ironrdp_graphics::progressive::ProgressiveDecoder;

    #[test]
    fn large_search_respects_cpu_and_column_limits() {
        use super::search_workers;
        assert_eq!(search_workers(38, 1580, 14), 6);
        assert_eq!(search_workers(38, 1580, 8), 4);
        assert_eq!(search_workers(38, 1580, 4), 1);
        assert_eq!(search_workers(2, 1580, 14), 1);
        assert_eq!(search_workers(2, 32768, 14), 2);
    }

    #[test]
    fn retina_scroll_survives_a_missed_recall_and_exact_return_repairs_one_tile() {
        const W: usize = 2048;
        const H: usize = 1024;
        let mut visible = vec![0; W * H * 4];
        for (i, row) in visible
            .as_chunks_mut::<{ W * 4 }>()
            .0
            .iter_mut()
            .enumerate()
        {
            for p in row.as_chunks_mut::<4>().0 {
                *p = [i as u8, (i >> 8) as u8, 16, 255];
            }
        }
        let mut scroll = visible.clone();
        scroll.rotate_left(W * 4 * 64);
        let saved = [20, 30, 40, 255].repeat(W * H);
        let motion = || {
            Some(Motion {
                surface: 1,
                saved: Some((2, &saved)),
                ..Default::default()
            })
        };
        let update =
            encode_update(W as u16, H as u16, &scroll, Some(&visible), 1, motion()).unwrap();
        assert!(!update.copies.is_empty());
        assert!(update.copies.iter().all(|c| c.source_surface_id == 1));

        let mut target = saved.clone();
        for edited in [false, true] {
            if edited {
                target[0] = 250;
            }
            let update =
                encode_update(W as u16, H as u16, &target, Some(&scroll), 2, motion()).unwrap();
            assert_eq!(update.copies.len(), 1);
            assert_eq!(update.copies[0].source_surface_id, 2);
            assert_eq!(update.copies[0].source_rectangle.bottom, H as u16);
            assert_eq!(update.bitmap.is_some(), edited);
            if let Some(data) = update.bitmap {
                let mut decoder = ProgressiveDecoder::new();
                let tiles = decoder
                    .decode_bitmap(1, 0, W as u16, H as u16, &data)
                    .unwrap();
                assert_eq!(tiles.len(), 1);
                assert_eq!((tiles[0].x_idx, tiles[0].y_idx), (0, 0));
            }
        }
    }

    #[test]
    fn overlay_reuse_tracks_original_edges_and_paints_the_next_level() {
        const DIMS: (u16, u16) = (512, 320);
        let mut old = [20, 20, 20, 255].repeat(512 * 320);
        for i in (0..512 * 320).step_by(2) {
            old[i * 4] = 200;
        }
        let mut frame = old.clone();
        // Distribute single-level rounding over many rows. Keep a separate
        // flat block to exercise the contrast requirement.
        for y in (0..320).step_by(2) {
            for x in (0..128).step_by(2) {
                frame[4 * (y * 512 + x)] += 1;
            }
        }
        let at = |x: usize, y: usize| 4 * (y * 512 + x);
        for y in 0..320 {
            old[at(380, y)..at(480, y)].fill(13);
            frame[at(380, y)..at(480, y)].fill(13);
        }
        frame[at(430, 5)] += 1;
        frame[at(20, 8) + 3] -= 1;
        frame[at(200, 4)..at(200, 4) + 4].fill(127);
        for y in 99..121 {
            frame[at(190, y)..at(459, y)].fill(121);
        }
        let (strips, represented) =
            crate::progressive::overlay_strips(DIMS, &old, &frame, true).unwrap();
        let retained = represented.unwrap();
        let mut replay = old.clone();
        for r in strips {
            for y in r.y..r.y + r.height {
                let row = at(r.x.into(), y.into())..at((r.x + r.width).into(), y.into());
                replay[row.clone()].copy_from_slice(&frame[row]);
            }
        }
        assert!(replay == retained);
        assert_eq!(retained[at(430, 5)], frame[at(430, 5)]);
        assert_eq!(retained[at(20, 8) + 3], frame[at(20, 8) + 3]);
        assert_eq!(retained[at(34, 10)], old[at(34, 10)]);
        assert!(retained
            .iter()
            .zip(&frame)
            .all(|(a, b)| a.abs_diff(*b) <= 1));
        frame[at(34, 10)] += 1;
        for y in 121..143 {
            frame[at(190, y)..at(459, y)].fill(122);
        }
        let (_, next) = crate::progressive::overlay_strips(DIMS, &retained, &frame, true).unwrap();
        assert_eq!(next.unwrap()[at(34, 10)], frame[at(34, 10)]);
    }

    #[test]
    fn isolated_edge_edit_cannot_enable_overlay_reuse() {
        let old = [20, 20, 20, 255, 200, 200, 200, 255].repeat(512 * 160);
        let mut new = old.clone();
        new[0] += 1;
        new[512 * 4..512 * 4 * 20].fill(60);
        assert!(crate::progressive::overlay_strips((512, 320), &old, &new, true).is_none());
    }

    #[test]
    fn exact_scroll_and_exposed_edit_match_a_reconstructed_frame() {
        const W: u16 = 256;
        const STRIDE: usize = W as usize * 4;
        let old: Vec<u8> = (0..256u16)
            .flat_map(|y| (0..W).flat_map(move |x| [x as u8, y as u8, 20, 255]))
            .collect();
        let mut new = old.clone();
        new[..192 * STRIDE].copy_from_slice(&old[64 * STRIDE..]);
        new[208 * STRIDE + 5 * 4] ^= 0xff;
        let mut dirty = super::super::damage_rects(W, W, &new, Some(&old), 2).unwrap();
        let copies = super::split(0, 0, W, super::Shift::Scroll(64), &old, &new, &mut dirty);
        assert!(!copies.is_empty());
        let exact = super::exact_repairs(STRIDE, &old, &new, &old, &copies, &dirty).unwrap();
        let (represented, repairs) = super::reference(STRIDE, &old, &new, &old, &copies, &dirty);
        assert!(represented.is_none());
        assert_eq!(
            repairs,
            [super::RfxRectangle {
                x: 5,
                y: 208,
                width: 1,
                height: 1
            }]
        );
        assert_eq!(exact, repairs);
    }

    #[test]
    fn trimmed_scroll_uses_copied_and_stationary_sources_in_the_same_repair() {
        const STRIDE: usize = 128 * 4;
        let old: Vec<u8> = (0..96u8).flat_map(|y| [y; STRIDE]).collect();
        let mut copy = crate::progressive::screen_copy(0, 0, 64, 48);
        copy.source_rectangle.left = 64;
        copy.source_rectangle.right = 128;
        copy.source_rectangle.top = 16;
        copy.source_rectangle.bottom = 64;
        let copies = [copy];
        let mut new = super::after_copies(STRIDE, &old, &old, &copies);
        // A stationary pixel inside the move must still be repainted.
        new[17 * STRIDE + 4] = old[17 * STRIDE + 4];
        new[17 * STRIDE + 70 * 4] ^= 0xff;
        let mut runs = [
            super::RfxRectangle {
                x: 0,
                y: 12,
                width: 64,
                height: 16,
            },
            super::RfxRectangle {
                x: 64,
                y: 12,
                width: 64,
                height: 16,
            },
        ];
        let plan = |pixels: &[u8], runs: &[_]| {
            super::exact_repairs(STRIDE, &old, pixels, &old, &copies, runs)
        };
        let (represented, expected) = super::reference(STRIDE, &old, &new, &old, &copies, &runs);
        assert!(represented.is_none());
        assert_eq!(expected.len(), 2);
        assert_eq!(plan(&new, &runs).unwrap(), expected);
        runs[0].width -= 1;
        assert!(plan(&new, &runs).is_none());
        runs[0].width += 1;
        // Even a one-level difference just outside the strip must be retained.
        for row in [11, 28] {
            new[row * STRIDE] ^= 1;
            assert!(plan(&new, &runs).is_none());
            new[row * STRIDE] ^= 1;
        }
    }

    #[test]
    fn sparse_scroll_strips_match_full_reconstruction_at_nonzero_offsets() {
        const STRIDE: usize = 448 * 4;
        let old: Vec<u8> = (0..192u8)
            .flat_map(|y| (0..448).flat_map(move |x| [x as u8, y, (x >> 8) as u8, 255]))
            .collect();
        let mut copy = crate::progressive::screen_copy(0, 0, 320, 96);
        copy.source_rectangle.left = 64;
        copy.source_rectangle.right = 384;
        copy.destination_points[0].x = 32;
        copy.destination_points[0].y = 32;
        let copies = [copy];
        let mut new = super::after_copies(STRIDE, &old, &old, &copies);
        let run = super::RfxRectangle {
            x: 32,
            y: 48,
            width: 320,
            height: 64,
        };
        // Both rows span the width. Only the strip scan can omit the gap.
        for row in [48, 111] {
            for x in 32..352 {
                new[row * STRIDE + x * 4] ^= 1;
            }
        }
        let runs = [run];
        let (represented, expected) = super::reference(STRIDE, &old, &new, &old, &copies, &runs);
        assert!(represented.is_none());
        assert_eq!(expected.len(), 2);
        assert!(expected.iter().all(|r| r.height == 1 && r.width == 320));
        assert_eq!(
            super::exact_repairs(STRIDE, &old, &new, &old, &copies, &runs),
            Some(expected)
        );

        // Fragmentation alone should not force a full reference rebuild.
        let clean = super::after_copies(STRIDE, &old, &old, &copies);
        let fragments: Vec<_> = (0..65)
            .map(|x| super::RfxRectangle {
                x,
                y: 150,
                width: 1,
                height: 1,
            })
            .collect();
        assert_eq!(
            super::exact_repairs(STRIDE, &old, &clean, &old, &copies, &fragments),
            Some(Vec::new())
        );
    }

    #[test]
    fn stationary_edits_inside_a_scroll_use_the_post_copy_pixels() {
        let stride = 80 * 4;
        let old: Vec<u8> = (0..64u8).flat_map(|y| [y; 80 * 4]).collect();
        let mut new = old.clone();
        new[8 * stride..40 * stride].copy_from_slice(&old[16 * stride..48 * stride]);
        let index = 25 * stride + 32 * 4;
        new[index..index + 4].copy_from_slice(&old[index..index + 4]);
        let mut copy = crate::progressive::screen_copy(0, 0, 80, 32);
        copy.source_rectangle.top = 16;
        copy.source_rectangle.bottom = 48;
        copy.destination_points[0].y = 8;
        let rect = super::RfxRectangle {
            x: 13,
            y: 17,
            width: 43,
            height: 20,
        };
        let (reference, repairs) = super::reference(stride, &old, &new, &old, &[copy], &[rect]);
        assert!(reference.is_none());
        assert_eq!(
            repairs,
            [super::RfxRectangle {
                x: 32,
                y: 25,
                width: 1,
                height: 1
            }]
        );
    }

    #[test]
    fn scroll_repairs_trim_tile_padding_before_enforcing_the_pixel_limit() {
        // Eight 17-tile runs. Only 16 tiles per row have new pixels.
        const STRIDE: usize = 1152 * 4;
        let old = vec![0; STRIDE * 576];
        let mut new = old.clone();
        for row in new[64 * STRIDE..].as_chunks_mut::<STRIDE>().0 {
            row[32 * 4..1056 * 4].fill(255);
        }
        let mut copy = crate::progressive::screen_copy(0, 0, 1152, 64);
        copy.source_rectangle.top = 512;
        copy.source_rectangle.bottom = 576;
        let mut runs: Vec<_> = (64..576)
            .step_by(64)
            .map(|y| super::RfxRectangle {
                x: 0,
                y,
                width: 1088,
                height: 64,
            })
            .collect();
        let check = |pixels: &[u8], runs: &[_], copies: &[_]| {
            super::reference(STRIDE, &old, pixels, &old, copies, runs).1
        };
        let copies = [copy];
        let trimmed = check(&new, &runs, &copies);
        assert_eq!(trimmed.len(), 8);
        assert!(trimmed.iter().all(|r| r.x == 32 && r.width == 1024));
        assert!(check(&new, &runs, &[]).is_empty());

        // A single extra column of damage breaks the final limit.
        new[64 * STRIDE + 31 * 4] = 255;
        assert!(check(&new, &runs, &copies).is_empty());
        new[64 * STRIDE + 31 * 4] = 0;
        // Even a compressible update must respect the comparison limit.
        runs[0].width = 1152;
        assert!(check(&new, &runs, &copies).is_empty());
    }

    #[test]
    fn a_joined_outline_still_excludes_its_unchanged_interior() {
        const W: usize = 80;
        const H: usize = 1600;
        let before = vec![0; W * H * 4];
        let mut after = before.clone();
        for (i, p) in after.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if i % W == 0 || i % W == W - 1 || i / W == 0 || i / W == H - 1 {
                p[0] = 255;
            }
        }
        // Simulate the remaining horizontal runs after a scroll elsewhere.
        let runs: Vec<_> = (0..H as u16)
            .step_by(64)
            .map(|y| super::RfxRectangle {
                x: 0,
                y,
                width: W as u16,
                height: 64,
            })
            .collect();
        let pieces = super::repairs(W * 4, &before, &after, &runs, true);
        assert_eq!(pieces.len(), 4);
        assert_eq!(super::super::area(&pieces) as usize, 2 * W + 2 * (H - 2));
    }

    #[test]
    fn fragmented_repairs_obey_both_the_scan_and_command_limits() {
        let limit = super::super::MAX_LARGE_REPAIRS;
        let height = limit * 2 + 1;
        let before = vec![0; height * 4];
        let after = vec![255; height * 4];
        let rows: Vec<_> = (0..height as u16)
            .map(|y| super::RfxRectangle {
                x: 0,
                y,
                width: 1,
                height: 1,
            })
            .collect();
        let plan = |runs: &[_], copied| super::repairs(4, &before, &after, runs, copied);
        let joined = plan(&rows[..2 * limit], true);
        assert_eq!(joined.len(), 1);
        assert_eq!(usize::from(joined[0].height), 2 * limit);
        assert!(plan(&rows[..2 * limit], false).is_empty());
        assert!(plan(&rows, true).is_empty());
        let separated: Vec<_> = rows.into_iter().step_by(2).collect();
        assert_eq!(plan(&separated[..limit], true).len(), limit);
        assert!(plan(&separated, true).is_empty());
    }

    #[test]
    fn sparse_repairs_rebuild_the_post_copy_image_including_both_edges() {
        const STRIDE: usize = 320 * 4;
        let mut before = vec![0; STRIDE * 96];
        for (i, byte) in before.iter_mut().enumerate() {
            *byte = (i % 241) as u8;
        }
        let mut after = before.clone();
        let run = super::RfxRectangle {
            x: 7,
            y: 9,
            width: 300,
            height: 72,
        };
        for (x, y, w, h) in [(7, 9, 2, 72), (36, 17, 55, 14), (291, 55, 16, 8)] {
            for row in y..y + h {
                for col in x..x + w {
                    after[row * STRIDE + col * 4 + 1] ^= 255;
                }
            }
        }
        let rects = super::repairs(STRIDE, &before, &after, &[run], false);
        assert_eq!(rects.len(), 3);
        assert_eq!(super::super::area(&rects), 2 * 72 + 55 * 14 + 16 * 8);
        for r in rects {
            for row in r.y..r.y + r.height {
                let start = usize::from(row) * STRIDE + usize::from(r.x) * 4;
                let span = start..start + usize::from(r.width) * 4;
                before[span.clone()].copy_from_slice(&after[span]);
            }
        }
        assert_eq!(before, after);
    }

    #[test]
    fn fragmented_or_dense_repairs_keep_the_original_rectangle() {
        let before = vec![0; 256 * 64 * 4];
        let run = super::RfxRectangle {
            x: 0,
            y: 0,
            width: 256,
            height: 64,
        };
        for step in [1, 8] {
            let mut after = before.clone();
            for x in (0..256).step_by(step).chain([255]) {
                for y in 0..64 {
                    after[(y * 256 + x) * 4] = 1;
                }
            }
            assert_eq!(
                super::repairs(256 * 4, &before, &after, std::slice::from_ref(&run), false),
                std::slice::from_ref(&run)
            );
        }
    }

    #[test]
    fn lossless_repairs_ignore_neighbouring_runs_and_unmodified_margins() {
        let old = vec![0u8; 80 * 48 * 4];
        let mut new = old.clone();
        for (x, y) in [(7, 4), (11, 10), (37, 9), (33, 22), (39, 6), (7, 29)] {
            new[(y * 80 + x) * 4 + 2] = 1;
        }
        let run = |x, y, width, height| super::RfxRectangle {
            x,
            y,
            width,
            height,
        };
        let runs = [run(10, 5, 29, 20), run(40, 5, 40, 20)];
        assert_eq!(
            super::repairs(80 * 4, &old, &new, &runs, false),
            [run(11, 9, 27, 14)]
        );
    }

    #[test]
    fn fixed_edges_sharing_a_tile_need_no_bitmap_in_either_direction() {
        // Only rows 13..51 scroll. The header and footer stay in place.
        let stride = 4 * 64;
        let old: Vec<u8> = (0..64u8).flat_map(|y| [y; 4 * 64]).collect();
        for dy in [-9i32, 9] {
            let mut new = old.clone();
            let start = (13 + dy) as usize * stride;
            new[13 * stride..51 * stride].copy_from_slice(&old[start..start + 38 * stride]);
            let rect = || super::RfxRectangle {
                x: 0,
                y: 0,
                width: 64,
                height: 64,
            };
            let mut moves = Vec::new();
            let mut r = rect();
            super::trim_run(&mut r, dy, stride, &old, &new, &mut moves);
            assert_eq!(r.height, 0);
            assert_eq!(moves.len(), 1);
            assert_eq!((moves[0].y, moves[0].height), (13, 38));

            // A single edit in the middle of the copied rows needs repair.
            new[34 * stride + 29] ^= 255;
            let mut r = rect();
            moves.clear();
            super::trim_run(&mut r, dy, stride, &old, &new, &mut moves);
            assert_eq!((r.y, r.height), (34, 1));
            assert_eq!(moves.len(), 1);
            assert_eq!((moves[0].y, moves[0].height), (13, 38));

            // When the command budget is spent, paint all changed rows.
            moves.resize_with(super::MAX_COPIES, rect);
            let mut r = rect();
            super::trim_run(&mut r, dy, stride, &old, &new, &mut moves);
            assert_eq!((r.y, r.height), (13, 38));
            assert_eq!(moves.len(), super::MAX_COPIES);
        }
    }

    #[test]
    fn resampled_scroll_keeps_the_original_source_across_moves_and_stationary_edits() {
        const W: u16 = 320;
        const H: u16 = 448;
        // Each line has a unique light/dark pattern. Every eighth pixel
        // changes slightly at an edge, breaking all exact row matches.
        let image = |offset: u16, variation: u8| {
            (offset..offset + H)
                .flat_map(|y| {
                    (0..W).flat_map(move |x| {
                        let light = x % 8 == 1 || (x % 4 == 2 && y & (1 << ((x % 64) / 4)) != 0);
                        let v = if light { 220 } else { 30 };
                        [if x % 8 == 0 { v + variation } else { v }, v, v, 255]
                    })
                })
                .collect::<Vec<_>>()
        };
        let a = image(0, 0);
        let b = image(13, 5);
        let c = image(26, 10);
        let d = image(39, 15);
        let step = |old: &[u8], new: &[u8], represented: Option<&[u8]>| {
            encode_update(
                W,
                H,
                new,
                Some(old),
                1,
                Some(Motion {
                    represented,
                    ..Default::default()
                }),
            )
            .unwrap()
        };
        let first = step(&a, &b, None);
        assert!(!first.copies.is_empty());
        let origin = first.represented.as_deref().unwrap();
        assert_eq!(origin[0], 30);
        assert_eq!(origin[origin.len() - 8 * 4], 35); // exposed strip
        let still = step(&b, &b, Some(origin));
        assert!(still.copies.is_empty() && still.bitmap.is_none());
        let mut caret = b.clone();
        caret[0] = 240;
        let edited = step(&b, &caret, Some(origin));
        assert!(edited.copies.is_empty() && edited.bitmap.is_some());
        let reference = edited.represented.as_deref().unwrap();
        assert_eq!(reference[0], 240);
        assert_eq!(reference[64 * 4], 30);
        let second = step(&caret, &c, Some(reference));
        let origin = second.represented.as_deref().unwrap();
        assert_eq!(origin[64 * 4], 30);
        let third = step(&c, &d, Some(origin));
        // The last step is just +5, but +15 relative to the copied sample.
        assert!(third.bitmap.is_some());
        assert_eq!(third.represented.as_deref().unwrap_or(&d)[64 * 4], 45);
        let reset = encode_update(
            W,
            H,
            &c,
            None,
            2,
            Some(Motion {
                represented: Some(origin),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(reset.represented.is_none() && reset.copies.is_empty() && reset.bitmap.is_some());
    }

    #[test]
    fn reject_flat_changes_isolated_marks_alpha_and_large_or_dense_edge_errors() {
        let old = [30u8, 30, 30, 255].repeat(64 * 64);
        let matches = |a: &[u8], b: &[u8]| super::matches_tile(a, b, 256, 0, 0, 64, 64);
        let mut new = old.clone();
        for p in new.as_chunks_mut::<4>().0.iter_mut().take(128) {
            p[0] += 1;
        }
        assert!(!matches(&old, &new));
        let mut stripes = old;
        for p in stripes.as_chunks_mut::<8>().0 {
            p[4..7].fill(220);
        }
        for (count, index, delta) in [(1, 0, 1), (64, 3, 1), (64, 0, 13), (2048, 0, 4)] {
            let mut new = stripes.clone();
            for p in new.as_chunks_mut::<8>().0.iter_mut().take(count) {
                p[index] = p[index].abs_diff(delta);
            }
            assert!(!matches(&stripes, &new));
        }
    }

    #[test]
    fn touching_scroll_rows_become_one_copy_in_each_direction() {
        const W: u16 = 256;
        let old: Vec<u8> = (0..384u16)
            .flat_map(|y| (0..W).flat_map(move |x| [x as u8, y as u8, (y >> 8) as u8, 255]))
            .collect();
        for (dx, dy) in [(0, 11), (0, -11), (9, 0), (-9, 0)] {
            let mut next = old.clone();
            for y in 64..320i32 {
                let from = ((y + dy) * i32::from(W) + 64 + dx) as usize * 4;
                let to = (y * i32::from(W) + 64) as usize * 4;
                next[to..to + 512].copy_from_slice(&old[from..from + 512]);
            }
            let mut dirty = vec![super::RfxRectangle {
                x: 64,
                y: 64,
                width: 128,
                height: 256,
            }];
            let copies = super::split(
                1,
                1,
                W,
                super::Shift::Exact { dx, dy },
                &old,
                &next,
                &mut dirty,
            );
            assert!(dirty.is_empty());
            assert_eq!(copies.len(), 1);
            assert!(super::after_copies(usize::from(W) * 4, &old, &old, &copies) == next);
        }
    }

    #[test]
    fn copies_preserve_sidebars_and_dirty_overlays_in_both_directions() {
        // Odd dimensions exercise clipping. Column zero stays fixed. Only
        // the middle scrolls, with an unrelated change in one moving tile.
        const W: u16 = 447;
        const H: u16 = 789;
        let stride = usize::from(W) * 4;
        let old: Vec<u8> = (0..H)
            .flat_map(|y| (0..W).flat_map(move |x| [x as u8, y as u8, (y >> 8) as u8, 255]))
            .collect();
        for dy in [-512i32, -297, -27, 13, 123, 257, 512] {
            let mut next = old.clone();
            for y in 0..usize::from(H) {
                let sy = y as i32 + dy;
                if (0..i32::from(H)).contains(&sy) {
                    let span = |row: usize| row * stride + 64 * 4..row * stride + 384 * 4;
                    next[span(y)].copy_from_slice(&old[span(sy as usize)]);
                }
            }
            next[211 * stride + 199 * 4] = 42;
            let update = encode_update(
                W,
                H,
                &next,
                Some(&old),
                1,
                Some(Motion {
                    surface: 7,
                    ..Default::default()
                }),
            )
            .unwrap();
            assert!(!update.copies.is_empty());
            let mut replay = old.clone();
            for c in update.copies {
                assert_eq!((c.source_surface_id, c.destination_surface_id), (7, 7));
                let r = c.source_rectangle;
                let p = &c.destination_points[0];
                assert!(r.left >= 64 && r.right <= 384);
                assert_eq!(i32::from(r.top) - i32::from(p.y), dy);
                let src = replay.clone();
                for k in 0..r.bottom - r.top {
                    let at = |y: u16| {
                        usize::from(y) * stride + usize::from(r.left) * 4
                            ..usize::from(y) * stride + usize::from(r.right) * 4
                    };
                    replay[at(p.y + k)].copy_from_slice(&src[at(r.top + k)]);
                }
            }
            // Repaint source bytes in the decoded rectangles. Test coverage
            // and copy order independently from the lossy color transform.
            let mut decoder = ProgressiveDecoder::new();
            let seed = super::super::encode(W, H, &old, None, 0).unwrap().unwrap();
            decoder.decode_bitmap(1, 7, W, H, &seed).unwrap();
            for tile in decoder
                .decode_bitmap(1, 7, W, H, &update.bitmap.unwrap())
                .unwrap()
            {
                for r in tile.update_rectangles {
                    for y in r.top..r.bottom {
                        let begin = usize::from(y) * stride;
                        let row = begin + usize::from(r.left) * 4..begin + usize::from(r.right) * 4;
                        replay[row.clone()].copy_from_slice(&next[row]);
                    }
                }
            }
            assert!(replay == next, "uncovered damage for shift {dy}");
        }
    }

    #[test]
    fn sideways_copies_preserve_clipped_edges_and_overlapping_sources() {
        // Split the middle row with a one-pixel edit. At a shift over
        // one tile the two commands on that row can clobber each other.
        const W: u16 = 677;
        const H: u16 = 219;
        let stride = usize::from(W) * 4;
        let old: Vec<u8> = (0..H)
            .flat_map(|y| (0..W).flat_map(move |x| [x as u8, (x >> 8) as u8, y as u8, 255]))
            .collect();
        let seed = super::super::encode(W, H, &old, None, 0).unwrap().unwrap();
        for dx in [-128i32, -97, -11, 1, 17, 91, 128] {
            let mut next = old.clone();
            for row in next.chunks_exact_mut(stride) {
                if dx > 0 {
                    row.rotate_left(dx as usize * 4);
                } else {
                    row.rotate_right((-dx) as usize * 4);
                }
            }
            next[89 * stride + 327 * 4] ^= 1;
            let update =
                encode_update(W, H, &next, Some(&old), 1, Some(Motion::default())).unwrap();
            assert!(!update.copies.is_empty(), "missed dx={dx}");
            let mut actual = old.clone();
            for command in update.copies {
                let r = command.source_rectangle;
                let dest = &command.destination_points[0];
                assert_eq!(i32::from(r.left) - i32::from(dest.x), dx);
                assert_eq!(r.top, dest.y);
                assert!(r.right <= W && dest.x + (r.right - r.left) <= W);
                for y in r.top..r.bottom {
                    let start = usize::from(y) * stride;
                    let left = start + usize::from(r.left) * 4;
                    let right = start + usize::from(r.right) * 4;
                    let at = start + usize::from(dest.x) * 4;
                    actual.copy_within(left..right, at);
                    assert!(actual[at..at + right - left] == next[at..at + right - left]);
                }
            }
            // Check coverage independently of the lossy color transform.
            let mut decoder = ProgressiveDecoder::new();
            decoder.decode_bitmap(1, 0, W, H, &seed).unwrap();
            for tile in decoder
                .decode_bitmap(1, 0, W, H, &update.bitmap.unwrap())
                .unwrap()
            {
                for r in tile.update_rectangles {
                    for y in r.top..r.bottom {
                        let at = usize::from(y) * stride;
                        let range = at + usize::from(r.left) * 4..at + usize::from(r.right) * 4;
                        actual[range.clone()].copy_from_slice(&next[range]);
                    }
                }
            }
            assert!(actual == next, "unpainted damage for dx={dx}");
        }
    }

    fn horizontal_gradient() -> Vec<u8> {
        (0..512u16)
            .flat_map(|x| [x as u8, (x >> 8) as u8, 47, 255])
            .collect::<Vec<_>>()
            .repeat(256)
    }

    #[test]
    fn sideways_copies_require_the_represented_pixels_and_skip_overview() {
        let old = horizontal_gradient();
        let mut next = old.clone();
        for row in next.as_chunks_mut::<{ 512 * 4 }>().0 {
            row.rotate_left(37 * 4);
        }
        let stale = vec![21; old.len()];
        for motion in [
            None,
            Some(Motion {
                opening: true,
                ..Default::default()
            }),
            Some(Motion {
                represented: Some(&stale),
                ..Default::default()
            }),
        ] {
            let update = encode_update(512, 256, &next, Some(&old), 1, motion).unwrap();
            assert!(update.copies.is_empty() && update.bitmap.is_some());
        }
        let update =
            encode_update(512, 256, &next, Some(&old), 1, Some(Motion::default())).unwrap();
        assert!(!update.copies.is_empty());
    }

    #[test]
    fn a_larger_saved_pane_wins_over_a_sideways_copy() {
        let old = horizontal_gradient();
        let saved = [71, 55, 21, 255].repeat(512 * 256);
        let mut next = saved.clone();
        for row in next.as_chunks_mut::<{ 512 * 4 }>().0 {
            row[..192 * 4].copy_from_slice(&old[37 * 4..(37 + 192) * 4]);
        }
        let slot = Some((2, saved.as_slice()));
        for (saved, older) in [(slot, None), (None, slot)] {
            let update = encode_update(
                512,
                256,
                &next,
                Some(&old),
                1,
                Some(Motion {
                    saved,
                    older,
                    ..Default::default()
                }),
            )
            .unwrap();
            assert_eq!(update.copies.len(), 4);
            for c in update.copies {
                assert_eq!(c.source_surface_id, 2);
                assert_eq!(
                    (c.source_rectangle.left, c.source_rectangle.right),
                    (192, 512)
                );
            }
            assert!(update.bitmap.is_some());
        }
    }

    #[test]
    fn repeated_lines_agree_on_an_exact_vertical_move() {
        // Every scanline occurs four times. No single line identifies
        // its source, but a tile spans multiple transitions.
        const STRIDE: usize = 256 * 4;
        let old: Vec<u8> = (0..512)
            .flat_map(|y| [y as u8 / 4, (y / 4) as u8, 67, 255].repeat(256))
            .collect();
        let mut next = old.clone();
        next.copy_within(94 * STRIDE..478 * STRIDE, 64 * STRIDE);
        let dirty = super::super::damage_rects(256, 512, &next, Some(&old), 1).unwrap();
        assert!(super::displacement(STRIDE, &old, &next, &dirty).is_none());
        let update =
            encode_update(256, 512, &next, Some(&old), 1, Some(Motion::default())).unwrap();
        assert!(update.bitmap.is_none());
        assert!(super::after_copies(STRIDE, &old, &old, &update.copies) == next);
    }

    #[test]
    fn repeated_lines_cannot_vote_by_pixels_or_by_pattern() {
        const STRIDE: usize = 64 * 4;
        let dirty = [super::RfxRectangle {
            x: 0,
            y: 0,
            width: 64,
            height: 128,
        }];
        // Each bright mark has a unique column. Moving it up eight
        // rows gives a vote unless its source line is ambiguous.
        let mut old = vec![0; STRIDE * 128];
        let mut new = old.clone();
        for x in 0..8 {
            let dst = x * 4 * STRIDE + x * 4;
            let src = dst + 8 * STRIDE;
            old[src..src + 4].fill(255);
            new[dst..dst + 4].fill(255);
        }
        let shift = |before: &[u8], after: &[u8]| {
            super::displacement(STRIDE, before, after, &dirty).map(|r| r.0)
        };
        for brightness in [255, 254] {
            for x in 0..8 {
                new[x * 4 * STRIDE + x * 4] = brightness;
            }
            assert_eq!(shift(&old, &new), Some(8));
            for gap in [1, 2] {
                let mut duplicate = old.clone();
                for x in 0..8 {
                    let row = (x * 4 + 8) * STRIDE;
                    duplicate.copy_within(row..row + STRIDE, row + gap * STRIDE);
                }
                assert_eq!(shift(&duplicate, &new), None);
            }
        }
    }

    #[test]
    fn wide_votes_need_enough_overlap_and_cannot_displace_a_better_short_scroll() {
        const W: u16 = 256;
        const H: u16 = 768;
        const STRIDE: usize = W as usize * 4;
        let old: Vec<_> = (0..H)
            .flat_map(|y| (0..W).flat_map(move |x| [x as u8, y as u8, (y >> 8) as u8, 255]))
            .collect();
        let dirty = [super::RfxRectangle {
            x: 0,
            y: 0,
            width: W,
            height: H,
        }];
        let shift = |next: &[u8]| super::displacement(STRIDE, &old, next, &dirty).map(|x| x.0);
        let mut next = vec![0; old.len()];
        next[..64 * STRIDE].copy_from_slice(&old[320 * STRIDE..384 * STRIDE]);
        assert_eq!(shift(&next), None, "only one band matches");
        next[..256 * STRIDE].copy_from_slice(&old[320 * STRIDE..576 * STRIDE]);
        assert_eq!(shift(&next), Some(320));
        next[256 * STRIDE..704 * STRIDE].copy_from_slice(&old[283 * STRIDE..731 * STRIDE]);
        assert_eq!(shift(&next), Some(27));
        next.fill(0);
        next[..255 * STRIDE].copy_from_slice(&old[513 * STRIDE..]);
        assert_eq!(shift(&next), None, "outside the long search");
    }

    #[test]
    fn conflicting_row_votes_require_dominant_verified_coverage() {
        // Three sparse columns have as many unique samples as one dense
        // column going the other way. The larger pane should be copied.
        let width = 256;
        let height = 256;
        let stride = width * 4;
        let panes = |cut: usize, sparse: bool| {
            let mut old = vec![0; stride * height];
            for y in 0..height {
                for x in 0..width {
                    let i = y * stride + 4 * x;
                    let v = if x < cut && sparse && y % 12 != 0 {
                        0
                    } else {
                        y as u8
                    };
                    old[i..i + 4].copy_from_slice(&[v, v, v, 255]);
                }
            }
            let mut next = vec![0; old.len()];
            for y in 12..height {
                next[(y - 12) * stride..(y - 12) * stride + cut * 4]
                    .copy_from_slice(&old[y * stride..y * stride + cut * 4]);
                next[y * stride + cut * 4..(y + 1) * stride]
                    .copy_from_slice(&old[(y - 12) * stride + cut * 4..(y - 11) * stride]);
            }
            let dirty =
                super::super::damage_rects(width as u16, height as u16, &next, Some(&old), 1)
                    .unwrap();
            let choice = super::displacement(stride, &old, &next, &dirty);
            if sparse {
                // A different sidebar prevents restoring the entire view,
                // but all the moving area is present in a saved surface.
                let extend = |frame: &[u8], value: u8| {
                    frame
                        .chunks_exact(stride)
                        .flat_map(|row| {
                            row.iter()
                                .copied()
                                .chain(std::iter::repeat_n(value, stride))
                        })
                        .collect::<Vec<_>>()
                };
                let update = encode_update(
                    512,
                    256,
                    &extend(&next, 15),
                    Some(&extend(&old, 15)),
                    2,
                    Some(Motion {
                        surface: 2,
                        saved: Some((4, &extend(&next, 30))),
                        ..Default::default()
                    }),
                )
                .unwrap();
                assert!(update.bitmap.is_none());
                assert!(
                    !update.copies.is_empty()
                        && update.copies.iter().all(|c| c.source_surface_id == 4)
                );
            }
            choice
        };
        assert_eq!(panes(192, true), Some((12, true)));
        assert_eq!(panes(128, false), None);
    }

    #[test]
    fn stale_or_ambiguous_references_never_supply_a_copy() {
        let old = [3, 4, 5, 255].repeat(256 * 256);
        let new = [4, 5, 6, 255].repeat(256 * 256);
        for previous in [None, Some(&old[..8]), Some(old.as_slice())] {
            let u = encode_update(256, 256, &new, previous, 1, Some(Motion::default())).unwrap();
            assert!(u.copies.is_empty());
            assert_eq!(
                u.bitmap,
                super::super::encode(256, 256, &new, previous, 1).unwrap()
            );
        }
    }
}
