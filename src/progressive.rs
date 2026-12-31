//! RemoteFX Progressive payloads for EGFX clients without AVC.
//!
//! Each changed 64×64 tile is a self-contained TILE_SIMPLE (MS-RDPEGFX
//! 2.2.4.2.1.5.3). The reference is the source of the last *queued* frame.
//! A dropped capture therefore costs no decoder state or lost damage.

mod motion;
pub(crate) use motion::after_copies;

use anyhow::{ensure, Result};
use ironrdp_egfx::pdu::SurfaceToSurfacePdu;
use ironrdp_graphics::progressive::{
    encode_first_pass, rgba_to_ycbcr, COEFFICIENTS_PER_COMPONENT, TILE_DIM,
};
use ironrdp_pdu::codecs::rfx::progressive::{
    encode_progressive_stream, ComponentCodecQuant, ProgressiveBlock, ProgressiveContextPdu,
    ProgressiveFrameBeginPdu, ProgressiveFrameEndPdu, ProgressiveRegion, ProgressiveSyncPdu,
    ProgressiveTile, TileSimple,
};
use ironrdp_pdu::codecs::rfx::RfxRectangle;

const TILE: usize = TILE_DIM as usize;

// Fragmented scrolls can leave a few narrow runs per text row. The
// larger allowance only applies after copies and a costly bitmap.
pub(crate) const MAX_REPAIRS: usize = 24;
pub(crate) const MAX_LARGE_REPAIRS: usize = 32;
pub(crate) const MAX_LARGE_REPAIR_PIXELS: usize = 512 * 1024;

// Allow two saved surfaces for smaller frames or one for a Retina
// overview. Both policies cap the combined client pixel buffers at 16 MB.
pub(crate) const SMALL_FRAME_BYTES: usize = 8_000_000;
pub(crate) const MAX_REFERENCE_BYTES: usize = 16_000_000;

pub(crate) fn overlay_pixel_limit(frame_bytes: usize) -> usize {
    if frame_bytes > SMALL_FRAME_BYTES {
        512 * 1024
    } else {
        128 * 1024
    }
}

// A sparse overlay may touch most tiles but only a small part of the
// desktop. Bound the full comparison independently of the repair budget.
pub(crate) fn overlay_strips(
    (width, height): (u16, u16),
    reference: &[u8],
    pixels: &[u8],
    restored: bool,
) -> Option<(Vec<RfxRectangle>, Option<Vec<u8>>)> {
    let count = usize::from(width) * usize::from(height);
    if !(128 * 1024..=MAX_REFERENCE_BYTES / 4).contains(&count)
        || width > 4096
        || height > 4096
        || reference.len() != count * 4
        || pixels.len() != reference.len()
    {
        return None;
    }
    let screen = RfxRectangle {
        x: 0,
        y: 0,
        width,
        height,
    };
    let stride = usize::from(width) * 4;
    let runs = [screen];
    let fits = |strips: &[RfxRectangle]| {
        let painted = area(strips);
        strips.len() > 1
            && painted <= overlay_pixel_limit(pixels.len()) as u64
            && painted * 3 <= count as u64
    };
    if !restored {
        if let Some((strips, _)) = motion::scan_strips(stride, reference, pixels, &runs, false) {
            if fits(&strips) {
                return Some((strips, None));
            }
        }
    }
    let (strips, skipped) = motion::scan_strips(stride, reference, pixels, &runs, true)?;
    if skipped < 4096 || !fits(&strips) || area(&strips) < 4096 {
        return None;
    }
    // The actual client image retains the old samples wherever we did
    // not paint. Preserve them for later scrolls, saves and comparisons.
    let mut represented = reference.to_vec();
    for r in &strips {
        for y in r.y..r.y + r.height {
            let i = usize::from(y) * stride + usize::from(r.x) * 4;
            let line = i..i + usize::from(r.width) * 4;
            represented[line.clone()].copy_from_slice(&pixels[line]);
        }
    }
    Some((strips, Some(represented)))
}

// Matches MAX_REGION_CLIPPING_WORK in ironrdp_graphics::progressive.
const MAX_REGION_CLIPPING_WORK: u64 = 1 << 20;

// The usual RemoteFX base factors in *progressive* band order. IronRDP's
// rgba_to_ycbcr returns centered integer samples and encode_first_pass
// divides by 2^(factor - 6). No fixed-point shift is needed here. The zero
// LOSSLESS table is only the extra progressive quantization for TILE_SIMPLE.
const BASE: ComponentCodecQuant = ComponentCodecQuant {
    ll3: 6,
    hl3: 6,
    lh3: 6,
    hh3: 6,
    hl2: 7,
    lh2: 7,
    hh2: 8,
    hl1: 8,
    lh1: 8,
    hh1: 9,
};

// On a large fresh redraw or scroll, take one bit less detail from low-contrast
// colour differences. The luma plane and each plane's coarse levels (LL3)
// keep their original precision. Strong colour edges use BASE throughout.
const SOFT_CHROMA: ComponentCodecQuant = ComponentCodecQuant {
    ll3: 6,
    hl3: 7,
    lh3: 7,
    hh3: 7,
    hl2: 8,
    lh2: 8,
    hh2: 9,
    hl1: 9,
    lh1: 9,
    hh1: 10,
};

fn low_contrast(plane: &[i16]) -> bool {
    let (mut min, mut max) = (i16::MAX, i16::MIN);
    for &v in plane {
        min = min.min(v);
        max = max.max(v);
    }
    min != max && max.abs_diff(min) <= 32
}

fn area(rects: &[RfxRectangle]) -> u64 {
    rects
        .iter()
        .map(|r| u64::from(r.width) * u64::from(r.height))
        .sum()
}

/// Compare a validated run at its original stride, skipping the interior
/// columns once they can no longer expand the changed bounds.
pub(crate) fn bounds(
    stride: usize,
    before: &[u8],
    after: &[u8],
    r: &RfxRectangle,
) -> Option<RfxRectangle> {
    let start = usize::from(r.x);
    let end = start + usize::from(r.width);
    let (mut left, mut right) = (end, start);
    let (mut top, mut bottom) = (r.y + r.height, 0);
    for (y, (a, b)) in before
        .chunks_exact(stride)
        .zip(after.chunks_exact(stride))
        .enumerate()
        .take(usize::from(r.y + r.height))
        .skip(usize::from(r.y))
    {
        if a[start * 4..end * 4] == b[start * 4..end * 4] {
            continue;
        }
        top = top.min(y as u16);
        bottom = y as u16 + 1;
        // Most changed rows do not expand either margin. Compare a
        // margin in bulk before finding the individual changed pixel.
        let outside = |range: std::ops::Range<usize>| {
            let a = &a[range.clone()];
            let b = &b[range];
            (a != b).then(|| a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0))
        };
        if let Some(pixels) = outside(start * 4..left * 4) {
            left = start + pixels.take_while(|(p, q)| p == q).count();
        }
        if let Some(pixels) = outside(right * 4..end * 4) {
            right = end - pixels.rev().take_while(|(p, q)| p == q).count();
        }
    }
    (top < bottom).then(|| RfxRectangle {
        x: left as u16,
        y: top,
        width: (right - left) as u16,
        height: bottom - top,
    })
}

fn scan_rows(
    width: u16,
    height: u16,
    bgra: &[u8],
    reference: &[u8],
    rows: &[u16],
) -> Vec<RfxRectangle> {
    let stride = usize::from(width) * 4;
    let mut rects: Vec<RfxRectangle> = Vec::new();
    for &y in rows {
        let h = (height - y).min(TILE_DIM);
        let band = usize::from(y) * stride..usize::from(y + h) * stride;
        if bgra[band.clone()] == reference[band] {
            continue;
        }
        for x in (0..width).step_by(TILE) {
            let w = (width - x).min(TILE_DIM);
            let start = usize::from(y) * stride + usize::from(x) * 4;
            let unchanged = (0..usize::from(h)).all(|row| {
                let i = start + row * stride;
                let end = i + usize::from(w) * 4;
                bgra[i..end] == reference[i..end]
            });
            if unchanged {
                continue;
            }

            // MS-RDPEGFX 2.2.4.2.1.5 requires all rectangles to be covered
            // by tiles. Merge adjacent tiles on a row, never across holes.
            if let Some(last) = rects.last_mut() {
                if last.y == y && last.x + last.width == x {
                    last.width += w;
                    continue;
                }
            }
            rects.push(RfxRectangle {
                x,
                y,
                width: w,
                height: h,
            });
        }
    }
    rects
}

fn scan_workers(bytes: usize, cpus: usize) -> usize {
    (bytes / (3 * 1024 * 1024))
        .min(cpus.saturating_sub(4))
        .clamp(1, 6)
}

/// Plan the entire region before encoding so a fragmented delta can be
/// widened without throwing away compressed tiles or encoding them twice.
fn damage_rects(
    width: u16,
    height: u16,
    bgra: &[u8],
    previous: Option<&[u8]>,
    workers: usize,
) -> Result<Vec<RfxRectangle>> {
    let full = RfxRectangle {
        x: 0,
        y: 0,
        width,
        height,
    };
    let Some(reference) = previous else {
        return Ok(vec![full]);
    };
    // Each stripe owns complete tile rows. Concatenating in row order
    // preserves the rectangle sequence and the decoder's clipping budget.
    let rows: Vec<_> = (0..height).step_by(TILE).collect();
    let scan = |part: &[u16]| scan_rows(width, height, bgra, reference, part);
    let rects = if workers > 1 && rows.len() >= 4 {
        parallel_chunks(&rows, workers, true, |part| Ok(scan(part)))?
            .into_iter()
            .flatten()
            .collect()
    } else {
        scan(&rows)
    };
    let dirty_tiles: u64 = rects
        .iter()
        .map(|r| u64::from(r.width.div_ceil(TILE_DIM)))
        .sum();
    if dirty_tiles == u64::from(width.div_ceil(TILE_DIM)) * u64::from(height.div_ceil(TILE_DIM)) {
        return Ok(vec![full]);
    }

    // The decoder scans existing runs on each insertion, then the union
    // once per tile. Disjoint horizontal runs give an upper bound on both.
    let runs = rects.len() as u64;
    let work = runs * (runs + 1) / 2 + runs * dirty_tiles;
    if work <= MAX_REGION_CLIPPING_WORK {
        return Ok(rects);
    }
    // The bounding box keeps the tile-aligned origin and clipped edges.
    // The encoder will include every intervening tile from the current image.
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for rect in rects {
        left = left.min(rect.x);
        top = top.min(rect.y);
        right = right.max(rect.x + rect.width);
        bottom = bottom.max(rect.y + rect.height);
    }
    Ok(vec![RfxRectangle {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }])
}

/// Encode a tightly packed top-down BGRA frame. Start each surface with
/// `previous = None` and index 0. Retain the previous snapshot and index
/// on an empty result or if the transport declines the update.
pub(crate) fn encode(
    width: u16,
    height: u16,
    bgra: &[u8],
    previous: Option<&[u8]>,
    frame_index: u32,
) -> Result<Option<Vec<u8>>> {
    Ok(encode_update(width, height, bgra, previous, frame_index, None)?.bitmap)
}

#[derive(Default)]
pub(crate) struct Motion<'a> {
    /// A Retina overview can restore a whole view. Avoid searching
    /// for a vertical scroll while windows are resizing independently.
    pub opening: bool,
    pub surface: u16,
    /// Source samples for the current client image when they differ from
    /// the last capture. The capture itself still determines new damage.
    pub represented: Option<&'a [u8]>,
    pub saved: Option<(u16, &'a [u8])>,
    pub older: Option<(u16, &'a [u8])>,
}

#[derive(Default)]
pub(crate) struct Update {
    pub copies: Vec<SurfaceToSurfacePdu>,
    pub bitmap: Option<Vec<u8>>,
    pub represented: Option<Vec<u8>>,
    /// Lossless repair bounds inside the painted runs. Compare against
    /// the source pixels *after* all copies, before the final bitmap.
    pub repairs: Vec<RfxRectangle>,
}

pub(crate) fn screen_copy(
    source: u16,
    destination: u16,
    width: u16,
    height: u16,
) -> SurfaceToSurfacePdu {
    SurfaceToSurfacePdu {
        source_surface_id: source,
        destination_surface_id: destination,
        source_rectangle: ironrdp_pdu::geometry::ExclusiveRectangle {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        },
        destination_points: vec![ironrdp_egfx::pdu::Point { x: 0, y: 0 }],
    }
}

/// Copy only from an established surface. A copy without bitmap damage is
/// a graphics frame, but does not advance the Progressive codec index.
pub(crate) fn encode_update(
    width: u16,
    height: u16,
    bgra: &[u8],
    previous: Option<&[u8]>,
    frame_index: u32,
    motion: Option<Motion<'_>>,
) -> Result<Update> {
    let stride = usize::from(width) * 4;
    ensure!(
        width != 0 && height != 0 && stride.checked_mul(usize::from(height)) == Some(bgra.len()),
        "invalid Progressive frame dimensions or BGRA length"
    );
    let previous =
        previous.filter(|p| p.len() == bgra.len() && (motion.is_none() || frame_index != 0));
    let parallel = motion.is_some();
    let workers = if parallel {
        scan_workers(bgra.len(), *CPUS)
    } else {
        1
    };
    let mut rects = damage_rects(width, height, bgra, previous, workers)?;
    if rects.is_empty() {
        return Ok(Update::default());
    }
    let large_redraw = motion.is_some() && previous.is_some() && area(&rects) >= 256 * 1024;
    let mut represented = None;
    let mut repairs = Vec::new();
    let copies = match (motion, previous) {
        (
            Some(Motion {
                surface,
                opening,
                represented: source,
                saved,
                older,
            }),
            Some(capture),
        ) => {
            let old = source.unwrap_or(capture);
            ensure!(
                old.len() == bgra.len(),
                "invalid Progressive copy reference"
            );
            // Replacing the whole surface is useful only when the target
            // looks much more like the offscreen image than the visible one.
            // Recompute *all* damage against that image, including overlays.
            let changed = area(&rects);
            let available = [saved, older]
                .into_iter()
                .flatten()
                .filter(|(id, reference)| {
                    *id != surface
                        && reference.len() == bgra.len()
                        && changed * 4 >= u64::from(width) * u64::from(height)
                });
            let restore = available
                .clone()
                .filter_map(|(id, reference)| {
                    // A failed optional scan only rules out this restore.
                    let fixup = damage_rects(width, height, bgra, Some(reference), workers).ok()?;
                    (area(&fixup) * 4 <= changed).then_some((id, reference, fixup))
                })
                .min_by_key(|(_, _, fixup)| area(fixup));
            if let Some((id, reference, fixup)) = restore {
                repairs = motion::repairs(stride, reference, bgra, &fixup, false);
                rects = fixup;
                vec![screen_copy(id, surface, width, height)]
            } else {
                let mut copies = Vec::new();
                let mut copy_source = old;
                let mut best = rects.clone();
                let mut contested = false;
                let animation = opening && changed * 4 >= u64::from(width) * u64::from(height);
                let shift = if animation {
                    None
                } else {
                    motion::displacement(stride, old, bgra, &rects)
                };
                if let Some((dy, multiple)) = shift {
                    contested = multiple;
                    copies = motion::split(
                        surface,
                        surface,
                        width,
                        motion::Shift::Scroll(dy),
                        old,
                        bgra,
                        &mut best,
                    );
                }
                if !animation
                    && copies.is_empty()
                    && old.len() <= MAX_REFERENCE_BYTES
                    && changed >= (4 * TILE * TILE) as u64
                {
                    if let Some(shift) = motion::translation(stride, old, bgra, &rects) {
                        // A saved pane may cover more than this fallback.
                        contested = true;
                        copies =
                            motion::split(surface, surface, width, shift, old, bgra, &mut best);
                    }
                }
                // A good scroll in one pane can lose to a saved view covering
                // both. Compare using the original damage, before trimming.
                // The single Retina snapshot is for whole-view recalls only.
                // On a miss, a real scroll can still use the visible surface.
                if bgra.len() <= SMALL_FRAME_BYTES
                    && (copies.is_empty() || (contested && !best.is_empty()))
                {
                    for (id, reference) in available {
                        let mut residual = rects.clone();
                        let candidate = motion::split(
                            id,
                            surface,
                            width,
                            motion::Shift::Saved,
                            reference,
                            bgra,
                            &mut residual,
                        );
                        if !candidate.is_empty() && area(&residual) < area(&best) {
                            best = residual;
                            copy_source = reference;
                            copies = candidate;
                        }
                    }
                }
                rects = best;
                let exact = match (source, copies.is_empty()) {
                    (Some(_), _) => None,
                    (None, true) => Some(motion::repairs(stride, old, bgra, &rects, false)),
                    (None, false) => {
                        motion::exact_repairs(stride, old, bgra, copy_source, &copies, &rects)
                    }
                };
                if let Some(plan) = exact {
                    repairs = plan;
                } else {
                    (represented, repairs) =
                        motion::reference(stride, old, bgra, copy_source, &copies, &rects);
                }
                copies
            }
        }
        _ => Vec::new(),
    };
    if rects.is_empty() {
        return Ok(Update {
            copies,
            bitmap: None,
            represented,
            repairs: Vec::new(),
        });
    }
    // Keep the same chroma precision when exposing new rows as when first
    // drawing the window. Saved-view fixups retain the full table.
    let compact = large_redraw
        && copies
            .first()
            .is_none_or(|copy| copy.source_surface_id == copy.destination_surface_id);
    let mut jobs = Vec::new();
    for rect in &rects {
        let right = rect.x + rect.width;
        let bottom = rect.y + rect.height;
        for y in (rect.y..bottom).step_by(TILE) {
            for x in (rect.x..right).step_by(TILE) {
                jobs.push(RfxRectangle {
                    x,
                    y,
                    width: (right - x).min(TILE_DIM),
                    height: (bottom - y).min(TILE_DIM),
                });
            }
        }
    }
    let batches = encode_batches(bgra, stride, &jobs, compact, parallel)?;
    let mut colour_table_used = false;
    let mut tiles = Vec::with_capacity(jobs.len());
    for batch in &batches {
        let planes = &batch.planes;
        for &(x_idx, y_idx, [y, cb, cr, end], [cb_table, cr_table]) in &batch.offsets {
            colour_table_used |= cb_table != 0 || cr_table != 0;
            tiles.push(ProgressiveTile::Simple(TileSimple {
                quant_idx_y: 0,
                quant_idx_cb: cb_table,
                quant_idx_cr: cr_table,
                x_idx,
                y_idx,
                flags: 0,
                y_data: &planes[y..cb],
                cb_data: &planes[cb..cr],
                cr_data: &planes[cr..end],
                tail_data: &[],
            }));
        }
    }
    if compact {
        tracing::trace!(
            colour_table_used,
            bytes = batches.iter().map(|b| b.planes.len()).sum::<usize>(),
            "Progressive large redraw"
        );
    }
    let mut blocks = Vec::with_capacity(5);
    if frame_index == 0 {
        blocks.push(ProgressiveBlock::Sync(ProgressiveSyncPdu));
        blocks.push(ProgressiveBlock::Context(ProgressiveContextPdu {
            context_id: 0,
            tile_size: TILE_DIM,
            flags: 0,
        }));
    }
    blocks.push(ProgressiveBlock::FrameBegin(ProgressiveFrameBeginPdu {
        frame_index,
        region_count: 1,
    }));
    blocks.push(ProgressiveBlock::Region(ProgressiveRegion {
        tile_size: TILE_DIM as u8,
        rects,
        quant_vals: if colour_table_used {
            vec![BASE, SOFT_CHROMA]
        } else {
            vec![BASE]
        },
        quant_prog_vals: vec![],
        flags: 0,
        tiles,
    }));
    blocks.push(ProgressiveBlock::FrameEnd(ProgressiveFrameEndPdu));
    let bitmap = encode_progressive_stream(&blocks)?;
    Ok(Update {
        copies,
        bitmap: Some(bitmap),
        represented,
        repairs,
    })
}

// TILE_SIMPLE components have no inter-tile history. Each worker has its own
// scratch space and output. Join in input order, keeping the bytes borrowed
// by the PDU until serialization completes.
type TileOffset = (u16, u16, [usize; 4], [u8; 2]);
#[derive(Default)]
struct Batch {
    planes: Vec<u8>,
    offsets: Vec<TileOffset>,
}

// Repeating a busy cut through a glyph over dozens of unused scanlines
// can cost more than the original tile. Extend to the first quiet row in
// the same tile before padding. The region still clips to the real damage.
fn padding_rows(bgra: &[u8], stride: usize, x: u16, y: u16, w: u16, h: u16) -> (u16, u16) {
    let top = y - y % TILE_DIM;
    let bottom = (usize::from(top) + TILE).min(bgra.len() / stride) as u16;
    let quiet = |row: u16| {
        let start = usize::from(row) * stride + usize::from(x) * 4;
        let line = &bgra[start..start + usize::from(w) * 4];
        line.as_chunks::<4>()
            .0
            .windows(2)
            .filter(|pair| pair[0] != pair[1])
            .take(4)
            .count()
            < 4
    };
    let mut first = y;
    let mut last = y + h;
    while first > top && !quiet(first) {
        first -= 1;
    }
    while last < bottom && !quiet(last - 1) {
        last += 1;
    }
    (first, last - first)
}

// A Retina redraw can involve nearly a thousand independent tiles. Keep
// the original four-way split for smaller updates and on smaller Macs.
// On larger hosts leave at least four logical CPUs for capture and other
// work. The thread running the encoder counts as one of the workers.
fn tile_workers(tiles: usize, cpus: usize) -> usize {
    if tiles < 192 {
        4
    } else {
        cpus.saturating_sub(4).clamp(4, 8)
    }
}

fn encode_batches(
    bgra: &[u8],
    stride: usize,
    jobs: &[RfxRectangle],
    compact: bool,
    parallel: bool,
) -> Result<Vec<Batch>> {
    let run = |rows: &[RfxRectangle]| -> Result<Batch> {
        let mut batch = Batch::default();
        let mut scratch = vec![0; usize::from(u16::MAX)];
        for job in rows {
            let (bounds, chroma) =
                encode_tile(bgra, stride, job, &mut scratch, &mut batch.planes, compact)?;
            batch
                .offsets
                .push((job.x / TILE_DIM, job.y / TILE_DIM, bounds, chroma));
        }
        Ok(batch)
    };
    if !parallel || jobs.len() < 48 {
        return Ok(vec![run(jobs)?]);
    }
    let workers = tile_workers(jobs.len(), *CPUS);
    parallel_chunks(jobs, workers, jobs.len() >= 192, run)
}

pub(crate) static CPUS: std::sync::LazyLock<usize> =
    std::sync::LazyLock::new(|| std::thread::available_parallelism().map_or(4, usize::from));

// Use the caller for the first chunk. Only large updates need
// the additional threads to match the encoder's user-initiated QoS.
pub(crate) fn parallel_chunks<T: Sync, U: Send>(
    jobs: &[T],
    workers: usize,
    interactive: bool,
    run: impl Fn(&[T]) -> Result<U> + Sync,
) -> Result<Vec<U>> {
    let run = &run;
    std::thread::scope(|scope| {
        let mut parts = jobs.chunks(jobs.len().div_ceil(workers));
        let first = parts.next().unwrap();
        let handles: Vec<_> = parts
            .map(|part| {
                // Thread creation is optional. Run locally on resource pressure.
                (
                    part,
                    std::thread::Builder::new().spawn_scoped(scope, move || {
                        if interactive {
                            #[cfg(target_os = "macos")]
                            crate::boost_thread_qos();
                        }
                        run(part)
                    }),
                )
            })
            .collect();
        let mut output = vec![run(first)?];
        for (part, handle) in handles {
            output.push(match handle {
                Ok(worker) => worker
                    .join()
                    .map_err(|_| anyhow::anyhow!("Progressive worker panicked"))??,
                Err(_) => run(part)?,
            });
        }
        Ok(output)
    })
}

/// Preserve the source rows at their original position inside the tile.
/// A clipped scroll strip can start partway down the tile (MS-RDPEGFX
/// 2.2.4.2.1.5). Extend edge samples over the padding to avoid artificial
/// high-contrast edges in the DWT.
fn encode_tile(
    bgra: &[u8],
    stride: usize,
    job: &RfxRectangle,
    scratch: &mut [u8],
    planes: &mut Vec<u8>,
    compact: bool,
) -> Result<([usize; 4], [u8; 2])> {
    let (y, height) = padding_rows(bgra, stride, job.x, job.y, job.width, job.height);
    let top = y % TILE_DIM;
    let origin = usize::from(y) * stride + usize::from(job.x) * 4;
    let mut rgba = [0; TILE * TILE * 4];
    for (row, dst) in rgba
        .as_chunks_mut::<{ TILE * 4 }>()
        .0
        .iter_mut()
        .enumerate()
    {
        let start = origin
            + row
                .saturating_sub(usize::from(top))
                .min(usize::from(height) - 1)
                * stride;
        let src = bgra[start..start + usize::from(job.width) * 4]
            .as_chunks::<4>()
            .0;
        let (pixels, padding) = dst.as_chunks_mut::<4>().0.split_at_mut(src.len());
        for (out, &[b, g, r, _]) in pixels.iter_mut().zip(src) {
            *out = [r, g, b, 255];
        }
        padding.fill(*pixels.last().unwrap());
    }
    let mut components = [[0i16; COEFFICIENTS_PER_COMPONENT]; 3];
    let [y, cb, cr] = &mut components;
    rgba_to_ycbcr(&rgba, y, cb, cr);
    let chroma = [
        u8::from(compact && low_contrast(cb)),
        u8::from(compact && low_contrast(cr)),
    ];
    let mut bounds = [planes.len(); 4];
    for ((component, end), table) in components
        .iter_mut()
        .zip(&mut bounds[1..])
        .zip([0, chroma[0], chroma[1]])
    {
        let len = encode_first_pass(
            component,
            scratch,
            if table == 0 { &BASE } else { &SOFT_CHROMA },
            &ComponentCodecQuant::LOSSLESS,
            false,
        )?;
        planes.extend_from_slice(&scratch[..len]);
        // RLGR may leave padding bits in the final byte unwritten.
        scratch[..len].fill(0);
        *end = planes.len();
    }
    Ok((bounds, chroma))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_bounds_expand_on_either_margin_and_ignore_outside_pixels() {
        let before = [0; 4 * 10 * 7];
        let mut after = before;
        let area = RfxRectangle {
            x: 1,
            y: 1,
            width: 8,
            height: 5,
        };
        let changed = |frame: &[u8]| bounds(40, &before, frame, &area);
        for (x, y) in [(0, 3), (9, 4), (5, 0), (5, 6)] {
            after[40 * y + 4 * x] = 1;
        }
        assert!(changed(&after).is_none());
        for (x, y) in [(4, 1), (2, 2), (6, 3), (4, 4), (4, 5)] {
            after[40 * y + 4 * x + 3] = 1;
        }
        assert_eq!(
            changed(&after),
            Some(RfxRectangle {
                x: 2,
                y: 1,
                width: 5,
                height: 5
            })
        );
    }

    #[test]
    fn scanning_complete_tile_rows_preserves_clipping_and_order() {
        assert_eq!(scan_workers(2388 * 1580 * 4, 14), 4);
        assert_eq!(scan_workers(2388 * 1580 * 4, 4), 1);
        assert_eq!(scan_workers(1192 * 788 * 4, 14), 1);
        assert_eq!(scan_workers(4096 * 4096 * 4, 14), 6);
        let (w, h) = (257u16, 449u16);
        let before = vec![0u8; usize::from(w) * usize::from(h) * 4];
        let mut after = before.clone();
        let check = |pixels: &[u8], expected: &[RfxRectangle]| {
            for workers in [1, 2, 3, 6] {
                let rects = damage_rects(w, h, pixels, Some(&before), workers).unwrap();
                assert_eq!(rects, expected);
            }
        };
        check(&after, &[]);
        let rect = |x, y, width, height| RfxRectangle {
            x,
            y,
            width,
            height,
        };
        for (x, y) in [
            (0usize, 0usize),
            (65, 0),
            (256, 0),
            (0, 192),
            (70, 383),
            (256, 448),
        ] {
            after[(y * usize::from(w) + x) * 4 + 3] = 1;
        }
        check(
            &after,
            &[
                rect(0, 0, 128, 64),
                rect(256, 0, 1, 64),
                rect(0, 192, 64, 64),
                rect(64, 320, 64, 64),
                rect(256, 448, 1, 1),
            ],
        );
        after.fill(1);
        check(&after, &[rect(0, 0, w, h)]);
    }

    #[test]
    fn skip_reconstruction_only_for_exact_copies_outside_repairs() {
        let old: Vec<u8> = (0..64).collect();
        let mut new = old.clone();
        let mut copy = screen_copy(1, 1, 2, 2);
        copy.destination_points[0].x = 2;
        copy.destination_points[0].y = 2;
        new[40..48].copy_from_slice(&old[..8]);
        new[56..64].copy_from_slice(&old[16..24]);
        let mut repair = RfxRectangle {
            x: 0,
            y: 2,
            width: 2,
            height: 2,
        };
        let exact = |pixels: &[u8], r: &RfxRectangle| {
            motion::exact_repairs(
                16,
                &old,
                pixels,
                &old,
                std::slice::from_ref(&copy),
                std::slice::from_ref(r),
            )
            .is_some()
        };
        assert!(exact(&new, &repair));
        repair.width += 1;
        assert!(!exact(&new, &repair));
        repair.width -= 1;
        new[63] ^= 1;
        assert!(!exact(&new, &repair));
    }
    use ironrdp_graphics::progressive::ProgressiveDecoder;
    use ironrdp_pdu::codecs::rfx::progressive::decode_progressive_stream;
    use ironrdp_pdu::geometry::ExclusiveRectangle;

    #[test]
    fn large_redraw_keeps_luma_and_high_contrast_colour_and_decodes() {
        let w = 512u16;
        let h = 512u16;
        let before = [32, 32, 32, 255].repeat(512 * 512);
        let after = (0..512 * 512)
            .flat_map(|i| {
                // Left half is tinted text. Right half has strong colour edges.
                let bright = (i % 512 + 7 * (i / 512)) % 17 < 5;
                match (i % 512 < 256, bright) {
                    (true, true) => [255u8, 255, 255, 255],
                    (true, false) => [59, 41, 19, 255],
                    (false, true) => [240, 12, 12, 255],
                    (false, false) => [12, 12, 240, 255],
                }
            })
            .collect::<Vec<_>>();
        let ordinary = encode(w, h, &after, Some(&before), 1).unwrap().unwrap();
        let update =
            encode_update(w, h, &after, Some(&before), 1, Some(Motion::default())).unwrap();
        assert!(update.copies.is_empty());
        let data = update.bitmap.unwrap();
        assert!(data.len() < ordinary.len());
        let plain = decode_progressive_stream(&ordinary).unwrap();
        let compact = decode_progressive_stream(&data).unwrap();
        let (ProgressiveBlock::Region(a), ProgressiveBlock::Region(b)) = (&plain[1], &compact[1])
        else {
            panic!("missing redraw region")
        };
        assert_eq!(a.quant_vals.len(), 1);
        assert_eq!(b.quant_vals.len(), 2);
        assert_eq!(a.tiles.len(), b.tiles.len());
        for (a, b) in a.tiles.iter().zip(&b.tiles) {
            let (ProgressiveTile::Simple(a), ProgressiveTile::Simple(b)) = (a, b) else {
                panic!("unexpected tile type")
            };
            assert_eq!(b.quant_idx_y, 0);
            assert_eq!(a.y_data, b.y_data);
            if a.x_idx < 4 {
                assert_eq!((b.quant_idx_cb, b.quant_idx_cr), (1, 1));
            } else {
                assert_eq!((b.quant_idx_cb, b.quant_idx_cr), (0, 0));
                assert_eq!((a.cb_data, a.cr_data), (b.cb_data, b.cr_data));
            }
        }
        let seed = encode(w, h, &before, None, 0).unwrap().unwrap();
        let mut decoder = ProgressiveDecoder::new();
        decoder.decode_bitmap(1, 0, w, h, &seed).unwrap();
        assert_eq!(decoder.decode_bitmap(1, 0, w, h, &data).unwrap().len(), 64);
        let repaint = encode_update(w, h, &after, None, 1, Some(Motion::default())).unwrap();
        assert_eq!(repaint.bitmap, Some(ordinary));
        let small = encode_update(
            512,
            64,
            &after[..512 * 64 * 4],
            Some(&before[..512 * 64 * 4]),
            1,
            Some(Motion::default()),
        )
        .unwrap();
        assert_eq!(
            small.bitmap,
            encode(
                512,
                64,
                &after[..512 * 64 * 4],
                Some(&before[..512 * 64 * 4]),
                1
            )
            .unwrap()
        );
    }

    #[test]
    fn clipped_scroll_preserves_the_bottom_thirteen_rows_at_native_offsets() {
        let (w, h) = (256u16, 256u16);
        let stride = usize::from(w) * 4;
        let old: Vec<u8> = (0..=255u8)
            .flat_map(|y| [y, y, y, 255].repeat(256))
            .collect();
        let mut next = old[13 * stride..].to_vec();
        for y in 0..13u8 {
            let v = 40 + y * 12;
            next.extend_from_slice(&[v, v, v, 255].repeat(256));
        }
        let mut decoder = ProgressiveDecoder::new();
        let seed = encode(w, h, &old, None, 0).unwrap().unwrap();
        decoder.decode_bitmap(1, 0, w, h, &seed).unwrap();
        let update = encode_update(w, h, &next, Some(&old), 1, Some(Motion::default())).unwrap();
        assert!(!update.copies.is_empty());
        let data = update.bitmap.unwrap();
        let tiles = decoder.decode_bitmap(1, 0, w, h, &data).unwrap();
        assert_eq!(tiles.len(), 4);
        for tile in tiles {
            assert_eq!(tile.y_idx, 3);
            assert_eq!(tile.update_rectangles.len(), 1);
            let r = &tile.update_rectangles[0];
            assert_eq!((r.top, r.bottom), (243, 256));
            for y in r.top..r.bottom {
                let offset = usize::from(y % 64) * 64 * 4;
                let expected = next[usize::from(y) * stride];
                for px in tile.pixels[offset..offset + 256].as_chunks::<4>().0 {
                    assert!(
                        px[..3].iter().all(|&v| v.abs_diff(expected) <= 5),
                        "row {y}: {px:?} expected {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn extra_tile_workers_require_a_large_redraw_and_spare_cores() {
        assert_eq!(tile_workers(191, 14), 4);
        assert_eq!(tile_workers(192, 4), 4);
        assert_eq!(tile_workers(900, 8), 4);
        assert_eq!(tile_workers(900, 10), 6);
        assert_eq!(tile_workers(900, 14), 8);
        assert_eq!(tile_workers(900, 32), 8);
    }

    #[test]
    fn parallel_full_repaints_match_serial_bytes_including_clipped_tiles() {
        for (w, h) in [(577u16, 315u16), (513, 421), (1021, 763)] {
            let pixels: Vec<_> = (0..usize::from(w) * usize::from(h))
                .flat_map(|i| [i as u8, (i / 431) as u8, (i / 27) as u8, 255])
                .collect();
            let serial = encode(w, h, &pixels, None, 0).unwrap().unwrap();
            let parallel = encode_update(w, h, &pixels, None, 0, Some(Motion::default())).unwrap();
            assert!(parallel.bitmap.unwrap() == serial);
        }
    }

    #[test]
    fn partial_recall_preserves_original_edge_samples_and_repaints_larger_edits() {
        let (w, h) = (512, 128);
        let before = [10, 20, 30, 255].repeat(w * h);
        let mut saved = [40, 40, 40, 255].repeat(w * h);
        let mut next = before.clone();
        for row in 0..h {
            for x in (0..w / 2).step_by(8) {
                let i = (row * w + x) * 4;
                saved[i] = 180;
            }
            let start = row * w * 4;
            next[start..start + w * 2].copy_from_slice(&saved[start..start + w * 2]);
            for x in (0..w / 2).step_by(8) {
                next[start + x * 4] += 2;
            }
        }
        next[0] = 255;
        let update = encode_update(
            w as u16,
            h as u16,
            &next,
            Some(&before),
            2,
            Some(Motion {
                surface: 3,
                saved: Some((4, &saved)),
                older: None,
                opening: false,
                represented: None,
            }),
        )
        .unwrap();
        assert!(update.bitmap.is_some());
        assert_eq!(update.copies.len(), 2);
        assert!(update.copies.iter().all(|c| c.source_surface_id == 4));
        let actual = update.represented.unwrap();
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let src = if x >= w / 2 || (x < 64 && y < 64) {
                    &next
                } else {
                    &saved
                };
                assert_eq!(&actual[i..i + 4], &src[i..i + 4]);
            }
        }
    }

    #[test]
    fn partial_restore_uses_exact_saved_tiles_and_preserves_untouched_copy_origins() {
        let (w, h) = (449u16, 257u16);
        let stride = usize::from(w) * 4;
        let before = [10u8, 20, 30, 255].repeat(449 * 257);
        let saved = [100u8, 120, 140, 255].repeat(449 * 257);
        let mut source = before.clone();
        source[0] += 1;
        let mut target = before.clone();
        // Return the right side to its saved state. One tiny edit must
        // force a bitmap tile, including when its error is just one level.
        for y in 0..257 {
            let row = y * stride + 256 * 4..(y + 1) * stride;
            target[row.clone()].copy_from_slice(&saved[row]);
        }
        target[stride + 300 * 4] += 1;
        let update = encode_update(
            w,
            h,
            &target,
            Some(&before),
            2,
            Some(Motion {
                surface: 7,
                saved: Some((9, &saved)),
                older: None,
                opening: false,
                represented: Some(&source),
            }),
        )
        .unwrap();
        assert_eq!(update.copies.len(), 5);
        for c in update.copies {
            let r = c.source_rectangle;
            assert_eq!((c.source_surface_id, c.destination_surface_id), (9, 7));
            assert_eq!(r.left, if r.top == 0 { 320 } else { 256 });
            assert_eq!(r.right, w);
            assert_eq!(
                (c.destination_points[0].x, c.destination_points[0].y),
                (r.left, r.top)
            );
        }
        target[0] = source[0];
        assert!(update.represented.unwrap() == target);
        let data = update.bitmap.unwrap();
        let blocks = decode_progressive_stream(&data).unwrap();
        let ProgressiveBlock::Region(region) = &blocks[1] else {
            panic!("missing fixup")
        };
        assert_eq!(
            region.rects,
            [RfxRectangle {
                x: 256,
                y: 0,
                width: 64,
                height: 64
            }]
        );
    }

    #[test]
    fn first_frame_round_trips_bgra_and_clips_partial_tiles() {
        let (w, h) = (65u16, 67u16);
        let colors = [
            [37, 112, 225],
            [155, 38, 10],
            [18, 185, 60],
            [237, 163, 125],
        ];
        let mut image = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let [b, g, r] = colors[usize::from(y / TILE_DIM * 2 + x / TILE_DIM)];
                image.extend_from_slice(&[b, g, r, 0]);
            }
        }
        let data = encode(w, h, &image, None, 0).unwrap().unwrap();
        let blocks = decode_progressive_stream(&data).unwrap();
        assert!(matches!(
            blocks.as_slice(),
            [
                ProgressiveBlock::Sync(_),
                ProgressiveBlock::Context(_),
                ProgressiveBlock::FrameBegin(_),
                ProgressiveBlock::Region(_),
                ProgressiveBlock::FrameEnd(_),
            ]
        ));
        let tiles = ProgressiveDecoder::new()
            .decode_bitmap(1, 0, w, h, &data)
            .unwrap();
        assert_eq!(tiles.len(), 4);
        for tile in tiles {
            let left = tile.x_idx * TILE_DIM;
            let top = tile.y_idx * TILE_DIM;
            assert_eq!(
                tile.update_rectangles,
                [ExclusiveRectangle {
                    left,
                    top,
                    right: w.min(left + TILE_DIM),
                    bottom: h.min(top + TILE_DIM)
                }]
            );
            let [b, g, r] = colors[usize::from(tile.y_idx * 2 + tile.x_idx)];
            for px in tile.pixels.as_chunks::<4>().0 {
                for (&actual, expected) in px.iter().zip([r, g, b, 255]) {
                    assert!(
                        actual.abs_diff(expected) <= 2,
                        "decoded {px:?} for {r} {g} {b}"
                    );
                }
            }
        }
    }

    #[test]
    fn sparse_change_skips_holes_and_needs_no_previous_decode() {
        let (w, h) = (193u16, 65u16);
        let before = vec![255; usize::from(w) * usize::from(h) * 4];
        assert!(encode(w, h, &before, Some(&before), 1).unwrap().is_none());
        let mut after = before.clone();
        // Two neighbors, a gap, the right edge and the bottom-right pixel.
        for i in [0, 64, 192, 193 * 65 - 1] {
            after[i * 4] = 0;
        }
        let data = encode(w, h, &after, Some(&before), 7).unwrap().unwrap();
        let blocks = decode_progressive_stream(&data).unwrap();
        let [ProgressiveBlock::FrameBegin(begin), ProgressiveBlock::Region(region), ProgressiveBlock::FrameEnd(_)] =
            blocks.as_slice()
        else {
            panic!("unexpected progressive delta");
        };
        assert_eq!(begin.frame_index, 7);
        assert_eq!(
            region.rects,
            [
                RfxRectangle {
                    x: 0,
                    y: 0,
                    width: 128,
                    height: 64
                },
                RfxRectangle {
                    x: 192,
                    y: 0,
                    width: 1,
                    height: 64
                },
                RfxRectangle {
                    x: 192,
                    y: 64,
                    width: 1,
                    height: 1
                },
            ]
        );
        let tiles = ProgressiveDecoder::new()
            .decode_bitmap(1, 0, w, h, &data)
            .unwrap();
        let mut coords: Vec<_> = tiles.iter().map(|t| (t.x_idx, t.y_idx)).collect();
        coords.sort_unstable();
        assert_eq!(coords, [(0, 0), (1, 0), (3, 0), (3, 1)]);
    }

    #[test]
    fn fragmented_4k_delta_decodes_within_clipping_budget() {
        // Skip the first tile row and column. The remaining 59×33
        // checkerboard has 974 isolated runs, over the decoder's budget.
        let (w, h) = (3840u16, 2160u16);
        let stride = usize::from(w) * 4;
        let before = vec![128; stride * usize::from(h)];
        let mut after = before.clone();
        for y in TILE_DIM..h {
            for x in (TILE_DIM..w).step_by(TILE) {
                if (x / TILE_DIM + y / TILE_DIM).is_multiple_of(2) {
                    let start = usize::from(y) * stride + usize::from(x) * 4;
                    after[start..start + TILE * 4].fill(220);
                }
            }
        }
        let data = encode(w, h, &after, Some(&before), 1).unwrap().unwrap();
        let blocks = decode_progressive_stream(&data).unwrap();
        let ProgressiveBlock::Region(region) = &blocks[1] else {
            panic!("missing progressive region");
        };
        assert_eq!(
            region.rects,
            [RfxRectangle {
                x: TILE_DIM,
                y: TILE_DIM,
                width: w - TILE_DIM,
                height: h - TILE_DIM,
            }]
        );
        assert_eq!(
            damage_rects(w, h, &after, Some(&before), 6).unwrap(),
            region.rects,
        );
        let tiles = ProgressiveDecoder::new()
            .decode_bitmap(1, 0, w, h, &data)
            .unwrap();
        assert_eq!(tiles.len(), 59 * 33);
        for tile in tiles {
            // Every hole must have real pixels, including the clipped last row.
            let left = tile.x_idx * TILE_DIM;
            let top = tile.y_idx * TILE_DIM;
            assert_eq!(
                tile.update_rectangles,
                [ExclusiveRectangle {
                    left,
                    top,
                    right: left + TILE_DIM,
                    bottom: h.min(top + TILE_DIM),
                }]
            );
            let expected = if (tile.x_idx + tile.y_idx) % 2 == 0 {
                220
            } else {
                128
            };
            assert!(tile.pixels[0].abs_diff(expected) <= 2);
        }
    }

    #[test]
    fn invalid_frame_is_rejected_and_wrong_size_reference_reseeds() {
        assert!(encode(0, 1, &[], None, 0).is_err());
        assert!(encode(8, 1, &[0; 31], None, 0).is_err());
        let data = encode(1, 1, &[200; 4], Some(&[]), 1).unwrap().unwrap();
        let tiles = ProgressiveDecoder::new()
            .decode_bitmap(1, 0, 1, 1, &data)
            .unwrap();
        assert_eq!(tiles.len(), 1);
    }

    // Continue the independent decoder's session after panel, caret and swatch.
    // A 13-pixel scroll ends inside a tile. Exercise both the offset at the
    // bottom and the overlapping copies in reverse order on the way back.
    #[test]
    fn synthetic_scroll_and_sparse_updates() {
        const STRIDE: usize = 512 * 4;
        let dir = std::env::var_os("MACRDP_PROGRESSIVE_FIXTURES").map(std::path::PathBuf::from);
        let save = |name: &str, data: &[u8]| {
            if let Some(dir) = &dir {
                std::fs::write(dir.join(name), data).unwrap();
            }
        };
        let rows: Vec<u8> = (0..320)
            .flat_map(|y| {
                let v = 32 + (y % 192) as u8;
                [v, v, v, 255].repeat(512)
            })
            .collect();
        save(
            "rows.rfx",
            &encode(512, 320, &rows, None, 3).unwrap().unwrap(),
        );
        let mut scrolled = rows.clone();
        scrolled.copy_within(13 * STRIDE.., 0);
        for (i, row) in scrolled[307 * STRIDE..]
            .as_chunks_mut::<STRIDE>()
            .0
            .iter_mut()
            .enumerate()
        {
            // Vary each exposed row so an off-by-one in tile padding is visible.
            for pixel in row.as_chunks_mut::<4>().0 {
                pixel[..3].fill(12 + 18 * i as u8);
            }
        }
        let motion = || {
            Some(Motion {
                surface: 1,
                ..Default::default()
            })
        };
        for (name, index, old, new, strip) in [
            ("up", 4, &rows, &scrolled, 307..320),
            ("down", 5, &scrolled, &rows, 0..13),
        ] {
            let update = encode_update(512, 320, new, Some(old), index, motion()).unwrap();
            assert!(!update.copies.is_empty());
            let mut moves = String::new();
            let mut replay = old.clone();
            for copy in update.copies {
                use std::fmt::Write;
                let r = copy.source_rectangle;
                assert_eq!(
                    (copy.source_surface_id, copy.destination_surface_id),
                    (1, 1)
                );
                assert_eq!(copy.destination_points.len(), 1);
                let dst = &copy.destination_points[0];
                assert_eq!((r.left, r.right, dst.x), (0, 512, 0));
                let (start, end, to) = (r.top as usize, r.bottom as usize, dst.y as usize);
                replay.copy_within(start * STRIDE..end * STRIDE, to * STRIDE);
                writeln!(moves, "{start} {end} {to}").unwrap();
            }
            let patch = strip.start * STRIDE..strip.end * STRIDE;
            replay[patch.clone()].copy_from_slice(&new[patch]);
            assert!(replay == *new);
            save(&format!("{name}.rows"), moves.as_bytes());
            save(&format!("{name}.rfx"), &update.bitmap.unwrap());
        }

        // Two distant tiles. The area between them must remain untouched.
        let mut sparse = rows.clone();
        for (x, y) in [(9, 21), (490, 284)] {
            for row in y..y + 12 {
                let i = row * STRIDE + x * 4;
                sparse[i..i + 3].fill(0);
            }
        }
        let update = encode_update(512, 320, &sparse, Some(&rows), 6, motion()).unwrap();
        assert!(update.copies.is_empty());
        assert_eq!(update.repairs.len(), 2);
        save("sparse.rfx", &update.bitmap.unwrap());
    }

    #[test]
    fn synthetic_ui_payload_sizes() {
        // Text-like strokes on a gently shaded panel and a blinking caret.
        // Counts codec payload bytes only, before DVC, ZGFX and transport.
        let mut panel = Vec::new();
        for y in 0..320 {
            for x in 0..512 {
                let value = if (32..450).contains(&x) && y % 24 < 12 && x % 9 < 5 {
                    40
                } else {
                    230 + (y / 16) as u8
                };
                panel.extend_from_slice(&[value, value, value, 255]);
            }
        }
        let seed = encode(512, 320, &panel, None, 0).unwrap().unwrap();
        let mut blink = panel.clone();
        for row in 24..38 {
            let i = (row * 512 + 451) * 4;
            blink[i..i + 3].fill(0);
        }
        let delta = encode(512, 320, &blink, Some(&panel), 1).unwrap().unwrap();
        // Optional independent decoder check in scripts/test-progressive-freerdp.sh.
        if let Some(dir) = std::env::var_os("MACRDP_PROGRESSIVE_FIXTURES") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("panel.rfx"), &seed).unwrap();
            std::fs::write(dir.join("caret.rfx"), &delta).unwrap();
            // A grayscale panel alone cannot expose swapped chroma planes.
            let mut color = blink.clone();
            for row in 256..320 {
                let start = row * 512 * 4;
                for px in color[start..start + 64 * 4].as_chunks_mut::<4>().0 {
                    px.copy_from_slice(&[37, 112, 225, 255]);
                }
            }
            let swatch = encode(512, 320, &color, Some(&blink), 2).unwrap().unwrap();
            std::fs::write(dir.join("swatch.rfx"), swatch).unwrap();
        }
        println!(
            "synthetic UI bytes: BGRA {}, Progressive {}, caret {}",
            panel.len(),
            seed.len(),
            delta.len()
        );
        assert!(seed.len() < panel.len() / 4);
        assert!(delta.len() < seed.len() / 4);
    }
}
