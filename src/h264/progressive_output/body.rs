//! Produce the optimized frame body outside the server mutex. IronRDP still
//! owns the surface, frame sequence, timestamps, flow control and DVC framing.
mod compress;

use super::super::ZgfxMessage;
use crate::progressive::Update;
use anyhow::{ensure, Result};
use ironrdp_core::encode_vec;
use ironrdp_dvc::DvcMessage;
use ironrdp_egfx::pdu::{Codec1Type, WireToSurface1Pdu};
use ironrdp_egfx::pdu::{Codec2Type, GfxPdu, PixelFormat, WireToSurface2Pdu};
use ironrdp_graphics::clearcodec::ClearCodecEncoder;
use ironrdp_graphics::zgfx;
use ironrdp_pdu::codecs::rfx::RfxRectangle;
use ironrdp_pdu::geometry::ExclusiveRectangle;

pub(super) const LARGE: usize = 48 * 1024;
pub(super) const COPY_PATCH_MIN: usize = 1024;
pub(super) const PATCH_MIN: usize = 5 * 1024;

fn bitmap(surface: u16, data: Vec<u8>) -> GfxPdu {
    GfxPdu::WireToSurface2(WireToSurface2Pdu {
        surface_id: surface,
        codec_id: Codec2Type::RemoteFxProgressive,
        codec_context_id: surface.into(),
        pixel_format: PixelFormat::XRgb,
        bitmap_data: data,
    })
}

fn wrap(pdu: GfxPdu, compress: bool) -> Result<DvcMessage> {
    let raw = encode_vec(&pdu)?;
    let bytes = compress
        .then(|| compress::progressive(&raw))
        .flatten()
        .unwrap_or_else(|| zgfx::wrap_uncompressed(&raw));
    Ok(Box::new(ZgfxMessage {
        bytes,
        name: "Progressive graphics command",
    }))
}

pub(super) struct Body {
    commands: Vec<DvcMessage>,
    marker: Vec<u8>,
    repairs: Vec<RfxRectangle>,
}

// Only compare the pixels that can still expand the horizontal bounds.
// Both images reflect the source samples represented on the client,
// including retained samples outside the current damage.
fn changed_rect(w: u16, h: u16, before: &[u8], after: &[u8]) -> Option<ExclusiveRectangle> {
    let stride = usize::from(w) * 4;
    if stride == 0 || before.len() != after.len() || after.len() != stride * usize::from(h) {
        return None;
    }
    let r = crate::progressive::bounds(
        stride,
        before,
        after,
        &ironrdp_pdu::codecs::rfx::RfxRectangle {
            x: 0,
            y: 0,
            width: w,
            height: h,
        },
    )?;
    Some(ExclusiveRectangle {
        left: r.x,
        top: r.y,
        right: r.x + r.width,
        bottom: r.y + r.height,
    })
}

enum Repairs<'a> {
    Residual,
    Overlay(&'a [RfxRectangle]),
    Redraw(&'a [RfxRectangle]),
}

// A small update above or below a moving window can pull a large amount
// of untouched desktop into its bounding box. Find the bounds in one pass
// through 64-row bands. Never drop damage when reaching the split limit.
fn redraw_regions(w: u16, h: u16, before: &[u8], after: &[u8]) -> Vec<RfxRectangle> {
    let stride = usize::from(w) * 4;
    let mut regions: Vec<RfxRectangle> = Vec::new();
    for y in (0..h).step_by(64) {
        let height = (h - y).min(64);
        let rows = usize::from(y) * stride..usize::from(y + height) * stride;
        let Some(r) = changed_rect(w, height, &before[rows.clone()], &after[rows]) else {
            continue;
        };
        let separate = regions.len() < 3;
        if let Some(last) = regions.last_mut() {
            let gap = y + r.top - (last.y + last.height);
            if !separate || gap < 128 {
                let right = r.right.max(last.x + last.width);
                last.x = last.x.min(r.left);
                last.width = right - last.x;
                last.height = y + r.bottom - last.y;
                continue;
            }
        }
        regions.push(RfxRectangle {
            x: r.left,
            y: y + r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
        });
    }
    // Keep the row splits. Only consider a further
    // side-by-side split in the largest remaining paint.
    if regions.len() < 3 {
        let largest = regions
            .iter()
            .enumerate()
            .max_by_key(|(_, r)| u32::from(r.width) * u32::from(r.height));
        if let Some((i, r)) = largest {
            if let Some((left, right)) = split_columns(stride, before, after, r) {
                regions[i] = left;
                regions.insert(i + 1, right);
            }
        }
    }
    regions
}

// Probe complete 64-pixel columns. A single different byte anywhere
// in the column rules it out, usually in the first few rows. Tighten
// both sides against the same represented images before accepting.
fn split_columns(
    stride: usize,
    before: &[u8],
    after: &[u8],
    r: &RfxRectangle,
) -> Option<(RfxRectangle, RfxRectangle)> {
    if r.width < 256 || u32::from(r.width) * u32::from(r.height) < 128 * 1024 {
        return None;
    }
    let trim = |x, width| {
        crate::progressive::bounds(
            stride,
            before,
            after,
            &RfxRectangle {
                x,
                width,
                ..r.clone()
            },
        )
    };
    // Every gap of 128 pixels contains at least one full 64-pixel
    // column. The first and last columns contain damage by construction.
    let end = r.x + r.width;
    let mut previous = r.x;
    let mut widest = 0;
    let mut split = None;
    for x in (r.x + 64..end).step_by(64) {
        let width = (end - x).min(64);
        let clean = (r.y..r.y + r.height).all(|y| {
            let start = usize::from(y) * stride + usize::from(x) * 4;
            let row = start..start + usize::from(width) * 4;
            before[row.clone()] == after[row]
        });
        if clean {
            continue;
        }
        if x > previous + 64 {
            // Include the untouched margins of the two adjacent dirty
            // columns. Aligned probes alone can miss an off-grid gap.
            let a = trim(previous, 64)?;
            let b = trim(x, width)?;
            let gap = b.x - (a.x + a.width);
            if gap >= 128 && gap > widest {
                widest = gap;
                split = Some((previous + 64, x));
            }
        }
        previous = x;
    }
    let (left_end, right_start) = split?;
    Some((
        trim(r.x, left_end - r.x)?,
        trim(right_start, end - right_start)?,
    ))
}

impl Body {
    pub(super) fn prepare(surface: u16, update: Update) -> Result<Self> {
        let mut commands = Vec::with_capacity(3);
        // MS-RDPEGFX 2.2.5 permits multiple complete graphics PDUs per
        // segmented payload. Preserve scroll order and wrap only once.
        if !update.copies.is_empty() {
            let mut raw = Vec::with_capacity(28 * update.copies.len());
            for copy in update.copies {
                raw.extend_from_slice(&encode_vec(&GfxPdu::SurfaceToSurface(copy))?);
            }
            commands.push(Box::new(ZgfxMessage {
                bytes: zgfx::wrap_uncompressed(&raw),
                name: "Progressive surface copies",
            }) as DvcMessage);
        }
        if let Some(data) = update.bitmap {
            commands.push(wrap(bitmap(surface, data), true)?);
        }
        ensure!(!commands.is_empty(), "empty Progressive update");
        let marker = zgfx::wrap_uncompressed(&encode_vec(&bitmap(surface, Vec::new()))?);
        Ok(Self {
            commands,
            marker,
            repairs: update.repairs,
        })
    }

    /// The optional reference describes a redraw or the result of a saved
    /// view recall. Only replace it if the chosen repair changed coverage.
    pub(super) fn prefer_lossless(
        &mut self,
        surface: u16,
        dims: (u16, u16),
        pixels: &[u8],
        reference: Option<&[u8]>,
        first: u8,
        represented: &mut Option<Vec<u8>>,
    ) -> usize {
        if let Some((count, next)) =
            reference.and_then(|base| self.prefer_overlay(surface, dims, pixels, base, first))
        {
            *represented = next;
            return count;
        }
        // Try compact strips first. Never discard surface copies.
        let count = self.prefer_repairs(surface, dims, pixels, first);
        if count != 0 || self.commands.len() != 1 {
            return count;
        }
        // Compare the planned paint with the previous client image.
        // Rounded edges left untouched on earlier frames can otherwise
        // stretch a small redraw across the whole screen. Sending exactly
        // the planned pixels also keeps the existing reference valid.
        let planned = represented.as_deref().unwrap_or(pixels);
        reference.map_or(0, |base| {
            self.prefer_clear(surface, dims, planned, base, first)
        })
    }

    /// Keep any surface copies, replacing only their final bitmap. Combining
    /// the independent commands in one ZGFX message lets similar text runs
    /// share compression history without referring to an earlier frame.
    pub(super) fn prefer_repairs(
        &mut self,
        surface: u16,
        dims: (u16, u16),
        pixels: &[u8],
        first: u8,
    ) -> usize {
        self.try_repairs(surface, dims, pixels, first, Repairs::Residual)
    }

    // The caller supplies the full image after any saved-view copies.
    // Only install a new reference together with a successful replacement.
    pub(super) fn prefer_overlay(
        &mut self,
        surface: u16,
        dims: (u16, u16),
        pixels: &[u8],
        reference: &[u8],
        first: u8,
    ) -> Option<(usize, Option<Vec<u8>>)> {
        let restored = self.commands.len() > 1;
        if !restored && self.bytes() < LARGE {
            return None;
        }
        let (strips, next) = crate::progressive::overlay_strips(dims, reference, pixels, restored)?;
        let count = self.try_repairs(surface, dims, pixels, first, Repairs::Overlay(&strips));
        (count > 0).then_some((count, next))
    }

    fn try_repairs(
        &mut self,
        surface: u16,
        (w, h): (u16, u16),
        pixels: &[u8],
        first: u8,
        plan: Repairs<'_>,
    ) -> usize {
        // A saved or scrolled pane can still leave a lot of glyphs to
        // send. Compare only the residual bitmap, keeping every copy.
        let has_copies = self.commands.len() > 1;
        let Some(last) = self.commands.last_mut() else {
            return 0;
        };
        let current = last.size();
        let large = has_copies && current >= LARGE;
        let redraw = matches!(plan, Repairs::Redraw(_));
        let (repairs, mut budget, raw_limit) = match plan {
            Repairs::Redraw(rects) => (
                rects,
                crate::progressive::SMALL_FRAME_BYTES / 4,
                1024 * 1024,
            ),
            Repairs::Overlay(rects) => (
                rects,
                crate::progressive::overlay_pixel_limit(pixels.len()),
                if large { 512 } else { 160 } * 1024,
            ),
            Repairs::Residual => {
                let limit = if large { 256 } else { 96 } * 1024;
                if has_copies && (COPY_PATCH_MIN..PATCH_MIN).contains(&current) {
                    // A scroll often leaves only a few rows to paint. Cap
                    // both the work and the raw data for these small wins.
                    if self.repairs.len() > 8 {
                        return 0;
                    }
                    (self.repairs.as_slice(), 32 * 1024, 16 * 1024)
                } else if !(PATCH_MIN..limit).contains(&current) {
                    return 0;
                } else if large {
                    (
                        self.repairs.as_slice(),
                        crate::progressive::MAX_LARGE_REPAIR_PIXELS,
                        512 * 1024,
                    )
                } else {
                    (self.repairs.as_slice(), 128 * 1024, 160 * 1024)
                }
            }
        };
        let max_repairs = if large {
            crate::progressive::MAX_LARGE_REPAIRS
        } else {
            crate::progressive::MAX_REPAIRS
        };
        if pixels.len() > crate::progressive::MAX_REFERENCE_BYTES
            || pixels.len() != usize::from(w) * usize::from(h) * 4
            || repairs.is_empty()
            || repairs.len() > max_repairs
        {
            return 0;
        }
        let mut runs = repairs.len(); // Each nonempty rectangle starts a new run.
        let mut encoder = ClearCodecEncoder::new();
        let mut raw = Vec::new();
        for (i, r) in repairs.iter().enumerate() {
            let area = usize::from(r.width) * usize::from(r.height);
            if area == 0
                || area > budget
                || r.width > 4096
                || u32::from(r.x) + u32::from(r.width) > u32::from(w)
                || u32::from(r.y) + u32::from(r.height) > u32::from(h)
            {
                return 0;
            }
            budget -= area;
            let region = crate::refine::TileRect {
                x: r.x,
                y: r.y,
                w: r.width,
                h: r.height,
            };
            let packed;
            let block = if area * 4 == pixels.len() {
                pixels
            } else {
                packed = crate::refine::copy_rect(pixels, usize::from(w) * 4, region);
                &packed
            };
            if redraw {
                // Stop dense redraws before allocating the run list. All
                // rectangles share the same pixel, run and byte limits.
                let mut prev = &block[..3];
                for p in block.as_chunks::<4>().0 {
                    if p[..3] != *prev {
                        runs += 1;
                        if runs > 240_000 {
                            return 0;
                        }
                        prev = &p[..3];
                    }
                }
            }
            let mut data = encoder.encode(block, r.width, r.height);
            data[1] = first.wrapping_add(i as u8);
            let pdu = GfxPdu::WireToSurface1(WireToSurface1Pdu {
                surface_id: surface,
                codec_id: Codec1Type::ClearCodec,
                pixel_format: PixelFormat::XRgb,
                destination_rectangle: ExclusiveRectangle {
                    left: r.x,
                    top: r.y,
                    right: r.x + r.width,
                    bottom: r.y + r.height,
                },
                bitmap_data: data,
            });
            let Ok(encoded) = encode_vec(&pdu) else {
                return 0;
            };
            raw.extend_from_slice(&encoded);
            if (!redraw && raw.len() > current * 4) || raw.len() > raw_limit {
                return 0;
            }
        }
        // Skip a full ZGFX search if even the sample has few repeats.
        const SAMPLE: usize = 16 * 1024;
        if redraw && raw.len() > current * 2 && raw.len() >= 2 * SAMPLE {
            let middle = raw.len() / 2;
            if !compress::clear(&raw[middle..middle + SAMPLE])
                .is_some_and(|sample| sample.len() * 2 < SAMPLE)
            {
                return 0;
            }
        }
        let Some(bytes) = compress::clear(&raw) else {
            return 0;
        };
        if bytes.len() > current * 4 / 5 {
            return 0;
        }
        *last = Box::new(ZgfxMessage {
            bytes,
            name: "ClearCodec repairs",
        });
        repairs.len()
    }

    /// An independent lossless redraw can compress much better on text.
    /// Only try it after the regular non-copy update has proved expensive.
    /// Keep that update intact until the alternative saves at least 20%.
    pub(super) fn prefer_clear(
        &mut self,
        surface: u16,
        (w, h): (u16, u16),
        pixels: &[u8],
        reference: &[u8],
        sequence: u8,
    ) -> usize {
        if self.bytes() < LARGE
            || self.commands.len() != 1
            || pixels.len() > crate::progressive::MAX_REFERENCE_BYTES
            || pixels.len() <= 1024 * 4
            || w > 4096
            || h > 4096
            || reference.len() != pixels.len()
            || usize::from(w) * usize::from(h) * 4 != pixels.len()
        {
            return 0;
        }
        let regions = redraw_regions(w, h, reference, pixels);
        let area: usize = regions
            .iter()
            .map(|r| usize::from(r.width) * usize::from(r.height))
            .sum();
        if area <= 1024 || area > crate::progressive::SMALL_FRAME_BYTES / 4 {
            return 0;
        }
        self.try_repairs(surface, (w, h), pixels, sequence, Repairs::Redraw(&regions))
    }

    pub(super) fn save_first(&mut self, visible: u16, spare: u16, w: u16, h: u16) -> Result<()> {
        let save = crate::progressive::screen_copy(visible, spare, w, h);
        self.commands
            .insert(0, wrap(GfxPdu::SurfaceToSurface(save), false)?);
        Ok(())
    }

    pub(super) fn bytes(&self) -> usize {
        self.commands.iter().map(|cmd| cmd.size()).sum()
    }

    /// In the pinned IronRDP version send_remotefx_progressive_frame appends
    /// StartFrame, WireToSurface2, EndFrame. Reserve that frame with an empty
    /// bitmap, then replace *only* that exact marker before encoding DRDYNVC.
    /// No placeholder or partial batch is ever handed to the session writer.
    pub(super) fn install(self, batch: &mut Vec<DvcMessage>) -> Result<()> {
        ensure!(batch.len() >= 3, "missing Progressive graphics frame");
        let slot = batch.len() - 2;
        ensure!(
            batch[slot].size() == self.marker.len() && encode_vec(&*batch[slot])? == self.marker,
            "unexpected Progressive frame layout"
        );
        batch.splice(slot..=slot, self.commands);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironrdp_graphics::zgfx::Decompressor;

    fn trial_bitmap(size: usize) -> Vec<u8> {
        (0..size)
            .scan(19u32, |state, _| {
                *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                Some((*state >> 24) as u8)
            })
            .collect()
    }

    #[test]
    fn sparse_overlay_round_trips_the_entire_screen_across_sequence_wrap() {
        let fixtures =
            std::env::var_os("MACRDP_PROGRESSIVE_FIXTURES").map(std::path::PathBuf::from);
        check_overlay::<613, 337>(24, fixtures.as_deref());
    }

    #[test]
    fn retina_overlay_reconstructs_a_wide_selection_in_both_orientations() {
        check_overlay::<2388, 1580>(120, None);
        check_overlay::<1668, 2300>(120, None);
    }

    fn check_overlay<const W: usize, const H: usize>(
        height: usize,
        fixtures: Option<&std::path::Path>,
    ) {
        let dims = (W as u16, H as u16);
        let old = [1, 2, 3, 255].repeat(W * H);
        let mut pixels = old.clone();
        for y in 0..H {
            for x in 0..W {
                if x == 0
                    || x == W - 1
                    || y == 0
                    || y == H - 1
                    || ((78..78 + height).contains(&y) && (41..W - 90).contains(&x))
                    || (y == 114 + height && matches!(x, 35 | 68 | 161))
                {
                    let offset = 4 * (y * W + x);
                    pixels[offset..offset + 3].copy_from_slice(&[128, (x / 16) as u8, y as u8]);
                }
            }
        }
        let prepare = |size| {
            Body::prepare(
                4,
                Update {
                    bitmap: Some(trial_bitmap(size)),
                    ..Default::default()
                },
            )
            .unwrap()
        };
        if W == 2388 {
            // This selection needs about 75 KB. A smaller saving must
            // leave the original Progressive command intact.
            let mut smaller = prepare(80_000);
            let original = encode_vec(&*smaller.commands[0]).unwrap();
            assert!(smaller
                .prefer_overlay(4, dims, &pixels, &old, 254)
                .is_none());
            assert_eq!(encode_vec(&*smaller.commands[0]).unwrap(), original);
        }
        let mut body = prepare(if W > 1000 { 150_000 } else { 80_000 });
        assert!(body.bytes() >= LARGE);
        let (count, next) = body.prefer_overlay(4, dims, &pixels, &old, 254).unwrap();
        assert!(next.is_none());
        assert!((3..=24).contains(&count));
        let mut raw = Vec::new();
        Decompressor::new()
            .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut raw)
            .unwrap();
        let mut cursor = ironrdp_core::ReadCursor::new(&raw);
        let mut decoder = ironrdp_graphics::clearcodec::ClearCodecDecoder::new();
        // Export the actual ClearCodec payloads after ZGFX and EGFX decoding.
        // FreeRDP must reproduce the same pixels across the 255 -> 0 wrap.
        let mut rects = String::new();
        if let Some(dir) = fixtures {
            std::fs::write(dir.join("before.bgra"), &old).unwrap();
            std::fs::write(dir.join("after.bgra"), &pixels).unwrap();
        }
        let mut replay = old;
        for i in 0..count {
            let GfxPdu::WireToSurface1(pdu) = ironrdp_core::decode_cursor(&mut cursor).unwrap()
            else {
                panic!()
            };
            assert_eq!(pdu.surface_id, 4);
            assert_eq!(pdu.codec_id, Codec1Type::ClearCodec);
            assert_eq!(pdu.bitmap_data[1], 254u8.wrapping_add(i as u8));
            let r = pdu.destination_rectangle;
            if let Some(dir) = fixtures {
                use std::fmt::Write;
                writeln!(rects, "{} {} {} {}", r.left, r.top, r.right, r.bottom).unwrap();
                std::fs::write(dir.join(format!("repair-{i}.clear")), &pdu.bitmap_data).unwrap();
            }
            let width = r.right - r.left;
            let decoded = decoder
                .decode(&pdu.bitmap_data, width, r.bottom - r.top)
                .unwrap();
            for (row, line) in decoded.chunks_exact(usize::from(width) * 4).enumerate() {
                let at = ((usize::from(r.top) + row) * W + usize::from(r.left)) * 4;
                replay[at..at + line.len()].copy_from_slice(line);
            }
        }
        assert!(cursor.is_empty());
        assert!(replay == pixels);
        if let Some(dir) = fixtures {
            std::fs::write(dir.join("repairs.txt"), rects).unwrap();
        }
    }

    #[test]
    fn sparse_overlay_rejects_fragmentation_density_and_wrong_references() {
        let old = [3, 7, 9, 255].repeat(512 * 512);
        let mut sparse = old.clone();
        for y in (0..512).step_by(4) {
            sparse[y * 512 * 4] = 99;
        }
        let mut body = Body::prepare(
            1,
            Update {
                bitmap: Some(trial_bitmap(80_000)),
                ..Default::default()
            },
        )
        .unwrap();
        let original = encode_vec(&*body.commands[0]).unwrap();
        assert!(body.bytes() >= LARGE);
        let dense = vec![0; old.len()];
        for (reference, pixels) in [
            (&old[..], &sparse),
            (&old, &dense),
            (&old[4..], &sparse),
            (&old, &old),
        ] {
            assert!(body
                .prefer_overlay(1, (512, 512), pixels, reference, 0)
                .is_none());
            assert_eq!(encode_vec(&*body.commands[0]).unwrap(), original);
        }
    }

    #[test]
    fn a_scroll_beside_thin_borders_repairs_the_edges_without_the_interiors() {
        const W: usize = 1280;
        const H: usize = 768;
        let mut old = trial_bitmap(W * H * 4);
        for pixel in old.as_chunks_mut::<4>().0 {
            for component in &mut pixel[..3] {
                *component >>= 3;
            }
            pixel[3] = 255;
        }
        // The gap between the scroll and the first border is smaller
        // than a tile. Their bottom edges share a residual run.
        for (y, row) in old.as_chunks_mut::<{ W * 4 }>().0.iter_mut().enumerate() {
            for p in row[..624 * 4].as_chunks_mut::<4>().0 {
                p.copy_from_slice(&[31, y as u8, (y >> 8) as u8, 255]);
            }
        }
        let mut next = old.clone();
        for y in 0..H - 7 {
            let start = y * W * 4;
            let src = start + 7 * W * 4;
            next[start..start + 624 * 4].copy_from_slice(&old[src..src + 624 * 4]);
        }
        // Each two-pixel edge crosses many tile rows on a detailed desktop.
        for left in [638, 1000] {
            for y in 17..751 {
                for x in left..left + 208 {
                    if !(19..749).contains(&y) || x < left + 2 || x >= left + 206 {
                        let i = (y * W + x) * 4;
                        next[i..i + 4].copy_from_slice(&[64, 170, 225, 255]);
                    }
                }
            }
        }
        let dims = (W as u16, H as u16);
        let update = crate::progressive::encode_update(
            dims.0,
            dims.1,
            &next,
            Some(&old),
            1,
            Some(Default::default()),
        )
        .unwrap();
        assert!(!update.copies.is_empty());
        let mut actual = crate::progressive::after_copies(W * 4, &old, &old, &update.copies);
        let mut body = Body::prepare(0, update).unwrap();
        let before = body.bytes();
        let count = body.prefer_repairs(0, dims, &next, 250);
        assert!(count > 0 && count <= crate::progressive::MAX_LARGE_REPAIRS);
        assert!(body.bytes() < before / 10);
        let mut client = Decompressor::new();
        let mut raw = Vec::new();
        for command in &body.commands {
            raw.clear();
            client
                .decompress(&encode_vec(&**command).unwrap(), &mut raw)
                .unwrap();
        }
        let mut cursor = ironrdp_core::ReadCursor::new(&raw);
        let mut decoder = ironrdp_graphics::clearcodec::ClearCodecDecoder::new();
        for i in 0..count {
            let GfxPdu::WireToSurface1(pdu) = ironrdp_core::decode_cursor(&mut cursor).unwrap()
            else {
                panic!()
            };
            assert_eq!(pdu.bitmap_data[1], 250u8.wrapping_add(i as u8));
            let r = pdu.destination_rectangle;
            let width = r.right - r.left;
            let decoded = decoder
                .decode(&pdu.bitmap_data, width, r.bottom - r.top)
                .unwrap();
            for (y, line) in (r.top..r.bottom).zip(decoded.chunks_exact(usize::from(width) * 4)) {
                let start = (usize::from(y) * W + usize::from(r.left)) * 4;
                actual[start..start + line.len()].copy_from_slice(line);
            }
        }
        assert!(cursor.is_empty());
        assert!(actual == next);
    }

    #[test]
    fn sparse_repairs_keep_copy_order_and_wrap_after_the_last_sent_bitmap() {
        use ironrdp_pdu::codecs::rfx::RfxRectangle;
        let rects = vec![
            RfxRectangle {
                x: 13,
                y: 5,
                width: 276,
                height: 9,
            },
            RfxRectangle {
                x: 400,
                y: 33,
                width: 21,
                height: 8,
            },
            RfxRectangle {
                x: 128,
                y: 221,
                width: 320,
                height: 35,
            },
        ];
        check_repairs(rects, 30_000, 3);
    }

    #[test]
    fn small_copied_patches_must_fit_the_tighter_budget() {
        let strips = |count: u16| {
            (0..count)
                .map(|i| RfxRectangle {
                    x: 0,
                    y: i * 12,
                    width: 96,
                    height: 4,
                })
                .collect()
        };
        check_repairs(strips(3), 3000, 3);
        check_repairs(strips(3), 800, 0);
        check_repairs(strips(9), 3000, 0);
        check_repairs(
            vec![RfxRectangle {
                x: 0,
                y: 0,
                width: 512,
                height: 65,
            }],
            3000,
            0,
        );
    }

    #[test]
    fn extra_fragments_require_a_large_bitmap_and_still_wrap_in_order() {
        for (rows, size, expected) in [
            (24, 30_000, 24),
            (25, 30_000, 0),
            (25, 60_000, 25),
            (32, 60_000, 32),
            (33, 60_000, 0),
        ] {
            let rects = (0..rows)
                .map(|i| ironrdp_pdu::codecs::rfx::RfxRectangle {
                    x: i % 2 * 64,
                    y: i * 7,
                    width: 128,
                    height: 7,
                })
                .collect();
            check_repairs(rects, size, expected);
        }
    }

    fn check_repairs(
        rects: Vec<ironrdp_pdu::codecs::rfx::RfxRectangle>,
        size: usize,
        expected: usize,
    ) {
        let mut pixels = [0, 0, 0, 255].repeat(512 * 256);
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p[0] = (i / 512) as u8;
            p[2] = (i % 512 / 24) as u8;
        }
        let mut body = Body::prepare(
            4,
            Update {
                copies: vec![crate::progressive::screen_copy(5, 4, 512, 256)],
                bitmap: Some(trial_bitmap(size)),
                repairs: rects.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        let original = encode_vec(&*body.commands[0]).unwrap();
        let before = body.bytes();
        assert_eq!(body.prefer_repairs(4, (512, 256), &pixels, 254), expected);
        if expected == 0 {
            assert_eq!(body.bytes(), before);
            assert_eq!(encode_vec(&*body.commands[0]).unwrap(), original);
            return;
        }
        assert!(body.bytes() < before / 2);
        assert_eq!(body.commands.len(), 2);
        assert_eq!(encode_vec(&*body.commands[0]).unwrap(), original);
        let mut client = Decompressor::new();
        client.decompress(&original, &mut Vec::new()).unwrap();
        let mut raw = Vec::new();
        client
            .decompress(&encode_vec(&*body.commands[1]).unwrap(), &mut raw)
            .unwrap();
        let mut cursor = ironrdp_core::ReadCursor::new(&raw);
        let mut decoder = ironrdp_graphics::clearcodec::ClearCodecDecoder::new();
        for (i, rect) in rects.into_iter().enumerate() {
            let GfxPdu::WireToSurface1(pdu) = ironrdp_core::decode_cursor(&mut cursor).unwrap()
            else {
                panic!()
            };
            assert_eq!(pdu.surface_id, 4);
            assert_eq!(pdu.codec_id, Codec1Type::ClearCodec);
            assert_eq!(pdu.bitmap_data[1], 254u8.wrapping_add(i as u8));
            let d = pdu.destination_rectangle;
            assert_eq!(
                (d.left, d.top, d.right - d.left, d.bottom - d.top),
                (rect.x, rect.y, rect.width, rect.height)
            );
            let decoded = decoder
                .decode(&pdu.bitmap_data, rect.width, rect.height)
                .unwrap();
            for (row, line) in decoded
                .chunks_exact(usize::from(rect.width) * 4)
                .enumerate()
            {
                let start = ((usize::from(rect.y) + row) * 512 + usize::from(rect.x)) * 4;
                assert_eq!(line, &pixels[start..start + line.len()]);
            }
        }
        assert!(cursor.is_empty());
    }

    #[test]
    fn large_pane_repairs_keep_the_copy_and_bound_the_extra_work() {
        use ironrdp_pdu::codecs::rfx::RfxRectangle;
        let frame = [50, 66, 125, 255].repeat(1024 * 768);
        for (copy, height, expected) in [(true, 512, 8), (false, 512, 0), (true, 576, 0)] {
            let data = trial_bitmap(120 * 1024);
            let mut body = Body::prepare(
                1,
                Update {
                    copies: if copy {
                        vec![crate::progressive::screen_copy(2, 1, 1024, 768)]
                    } else {
                        Vec::new()
                    },
                    bitmap: Some(data),
                    repairs: (0..height)
                        .step_by(64)
                        .map(|y| RfxRectangle {
                            x: 0,
                            y,
                            width: 1024,
                            height: 64,
                        })
                        .collect(),
                    ..Default::default()
                },
            )
            .unwrap();
            let before = body.bytes();
            let first = encode_vec(&*body.commands[0]).unwrap();
            assert!(before > 96 * 1024);
            assert_eq!(body.prefer_repairs(1, (1024, 768), &frame, 251), expected);
            assert_eq!(encode_vec(&*body.commands[0]).unwrap(), first);
            if expected == 0 {
                assert_eq!(body.bytes(), before)
            } else {
                assert!(body.bytes() < before / 2)
            }
        }
    }

    #[test]
    fn rejected_repair_batches_preserve_every_original_command() {
        use ironrdp_pdu::codecs::rfx::RfxRectangle;
        let pixels = [1, 4, 7, 255].repeat(512 * 512);
        let rect = RfxRectangle {
            x: 0,
            y: 0,
            width: 64,
            height: 64,
        };
        for repairs in [
            vec![rect.clone(); 25],
            vec![
                rect.clone(),
                RfxRectangle {
                    x: 511,
                    ..rect.clone()
                },
            ],
            vec![RfxRectangle {
                width: 512,
                height: 512,
                ..rect.clone()
            }],
        ] {
            let mut body = Body::prepare(
                1,
                Update {
                    bitmap: Some(vec![0; 8192]),
                    repairs,
                    ..Default::default()
                },
            )
            .unwrap();
            let original = encode_vec(&*body.commands[0]).unwrap();
            assert_eq!(body.prefer_repairs(1, (512, 512), &pixels, 255), 0);
            assert_eq!(encode_vec(&*body.commands[0]).unwrap(), original);
        }
    }

    #[test]
    fn clear_non_aligned_redraw_covers_every_changed_pixel() {
        let old = [33, 44, 55, 255].repeat(181 * 139);
        let mut pixels = old.clone();
        assert!(changed_rect(181, 139, &old, &pixels).is_none());
        for (x, y) in [(73, 9), (17, 13), (168, 37), (70, 111)] {
            pixels[(y * 181 + x) * 4] = 217;
        }
        let rect = changed_rect(181, 139, &old, &pixels).unwrap();
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (17, 9, 169, 112)
        );
        let mut body = Body::prepare(
            1,
            Update {
                bitmap: Some(vec![0; 1]),
                ..Default::default()
            },
        )
        .unwrap();
        body.commands = vec![wrap(bitmap(1, vec![2; 150000]), false).unwrap()];
        assert_eq!(body.prefer_clear(1, (181, 139), &pixels, &old, 0), 1);
        let mut decoded = Vec::new();
        Decompressor::new()
            .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut decoded)
            .unwrap();
        let crop: Vec<_> = pixels
            .as_chunks::<{ 181 * 4 }>()
            .0
            .iter()
            .skip(9)
            .take(103)
            .flat_map(|row| row[17 * 4..169 * 4].iter().copied())
            .collect();
        let expected = GfxPdu::WireToSurface1(WireToSurface1Pdu {
            surface_id: 1,
            codec_id: Codec1Type::ClearCodec,
            pixel_format: PixelFormat::XRgb,
            destination_rectangle: rect,
            bitmap_data: ClearCodecEncoder::new().encode(&crop, 152, 103),
        });
        assert_eq!(decoded, encode_vec(&expected).unwrap());
        pixels[0] = 100;
        *pixels.last_mut().unwrap() = 0;
        let r = changed_rect(181, 139, &old, &pixels).unwrap();
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 181, 139));
    }

    #[test]
    fn retina_redraw_compresses_a_small_window_and_preserves_surrounding_pixels() {
        const W: usize = 2388;
        const H: usize = 1580;
        let dims = (W as u16, H as u16);
        let old = [65, 44, 32, 255].repeat(W * H);
        let mut frame = old.clone();
        // Deliberately unaligned edges. The run data crosses a ZGFX segment.
        for y in 319..895 {
            for x in 387..1411 {
                let at = (y * W + x) * 4;
                frame[at..at + 3].copy_from_slice(&[10 + (x / 8 % 50) as u8, (y % 13) as u8, 193]);
            }
        }
        let mut body = Body::prepare(
            4,
            Update {
                bitmap: Some(trial_bitmap(70_000)),
                repairs: vec![ironrdp_pdu::codecs::rfx::RfxRectangle {
                    x: 387,
                    y: 319,
                    width: 1024,
                    height: 576,
                }],
                ..Default::default()
            },
        )
        .unwrap();
        // Previously tolerated rounding outside the moving window can
        // span the entire desktop. Only the window needs a new paint.
        let mut capture = old.clone();
        for at in [0, old.len() - 4] {
            capture[at] += 1;
            frame[at] += 1;
        }
        let planned = crate::progressive::encode_update(
            dims.0,
            dims.1,
            &frame,
            Some(&capture),
            1,
            Some(crate::progressive::Motion {
                represented: Some(&old),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(planned.copies.is_empty());
        let mut represented = planned.represented;
        assert!(represented.is_some());
        let mut state = crate::refine::Refine::default();
        state.on_chunk_sent(0, 255);
        let seq = state.next_seq();
        let count = body.prefer_lossless(4, dims, &frame, Some(&old), seq, &mut represented);
        assert_eq!(count, 1);
        state.on_chunk_sent(seq, count);
        assert_eq!(state.next_seq(), 0);
        assert!(body.bytes() < 56_000);
        let mut raw = Vec::new();
        Decompressor::new()
            .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut raw)
            .unwrap();
        let GfxPdu::WireToSurface1(pdu) = ironrdp_core::decode(&raw).unwrap() else {
            panic!()
        };
        assert_eq!(pdu.surface_id, 4);
        assert_eq!(pdu.codec_id, Codec1Type::ClearCodec);
        let r = pdu.destination_rectangle;
        assert_eq!((r.left, r.top, r.right, r.bottom), (387, 319, 1411, 895));
        assert_eq!(pdu.bitmap_data[1], 255);
        let mut decoder = ironrdp_graphics::clearcodec::ClearCodecDecoder::new();
        let decoded = decoder.decode(&pdu.bitmap_data, 1024, 576).unwrap();
        let mut replay = old;
        for (y, line) in decoded.as_chunks::<{ 1024 * 4 }>().0.iter().enumerate() {
            let at = ((y + 319) * W + 387) * 4;
            replay[at..at + line.len()].copy_from_slice(line);
        }
        assert!(Some(&replay) == represented.as_ref());
        frame[0] -= 1;
        let last = frame.len() - 4;
        frame[last] -= 1;
        assert!(replay == frame);
    }

    #[test]
    fn rejected_strips_never_replace_a_saved_view_copy() {
        let before = [10, 20, 30, 255].repeat(512 * 512);
        let after = [20, 30, 40, 255].repeat(512 * 512);
        let mut body = Body::prepare(
            4,
            Update {
                bitmap: Some(trial_bitmap(LARGE - 30)),
                copies: vec![crate::progressive::screen_copy(2, 4, 512, 512)],
                ..Default::default()
            },
        )
        .unwrap();
        assert!(body.bytes() >= LARGE);
        let commands = |body: &Body| {
            body.commands
                .iter()
                .map(|cmd| encode_vec(&**cmd).unwrap())
                .collect::<Vec<_>>()
        };
        let original = commands(&body);
        let mut represented = Some(after.clone());
        assert_eq!(
            body.prefer_lossless(4, (512, 512), &after, Some(&before), 255, &mut represented),
            0
        );
        assert_eq!(commands(&body), original);
        assert!(represented.as_ref() == Some(&after));
    }

    #[test]
    fn side_by_side_redraw_skips_an_unchanged_window_and_replays_both_edges() {
        const W: usize = 2189;
        const H: usize = 1029;
        // The union is over the pixel limit. Damage at the right edge
        // shares rows with a large window on the left.
        let mut old = trial_bitmap(W * H * 4);
        for p in old.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        let mut frame = old.clone();
        for line in frame.as_chunks_mut::<{ W * 4 }>().0 {
            line[..1023 * 4]
                .as_chunks_mut::<4>()
                .0
                .fill([27, 40, 82, 255]);
        }
        for y in 470..486 {
            frame[(y * W + W - 32) * 4..(y + 1) * W * 4].fill(255);
        }
        let mut body = Body::prepare(
            4,
            Update {
                bitmap: Some(trial_bitmap(140_000)),
                ..Default::default()
            },
        )
        .unwrap();
        let dims = (W as u16, H as u16);
        let n = body.prefer_lossless(4, dims, &frame, Some(&old), 255, &mut None);
        assert_eq!(n, 2);
        let mut raw = Vec::new();
        Decompressor::new()
            .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut raw)
            .unwrap();
        let mut cursor = ironrdp_core::ReadCursor::new(&raw);
        let mut decoder = ironrdp_graphics::clearcodec::ClearCodecDecoder::new();
        let mut replay = old;
        for (i, edges) in [
            (0, 0, 1023, H as u16),
            ((W - 32) as u16, 470, W as u16, 486),
        ]
        .into_iter()
        .enumerate()
        {
            let GfxPdu::WireToSurface1(pdu) = ironrdp_core::decode_cursor(&mut cursor).unwrap()
            else {
                panic!()
            };
            assert_eq!(pdu.bitmap_data[1], 255u8.wrapping_add(i as u8));
            let r = pdu.destination_rectangle;
            assert_eq!((r.left, r.top, r.right, r.bottom), edges);
            let width = r.right - r.left;
            let decoded = decoder
                .decode(&pdu.bitmap_data, width, r.bottom - r.top)
                .unwrap();
            for (y, line) in decoded.chunks_exact(usize::from(width) * 4).enumerate() {
                let start = ((usize::from(r.top) + y) * W + usize::from(r.left)) * 4;
                replay[start..start + line.len()].copy_from_slice(line);
            }
        }
        assert!(cursor.is_empty());
        assert!(replay == frame);
    }

    #[test]
    fn unaligned_column_gap_wins_over_an_equal_number_of_clean_probes() {
        let before = vec![0; 1024 * 128 * 4];
        let mut after = vec![1; before.len()];
        for row in after.as_chunks_mut::<4096>().0 {
            row[64 * 4..128 * 4].fill(0);
            row[129 * 4..257 * 4].fill(0);
        }
        let split = redraw_regions(1024, 128, &before, &after);
        assert_eq!(split.len(), 2);
        assert_eq!((split[0].width, split[1].x), (129, 257));
        after[256 * 4] = 1;
        assert_eq!(redraw_regions(1024, 128, &before, &after).len(), 1);
    }

    #[test]
    fn column_split_checks_the_last_row_and_keeps_the_three_region_limit() {
        let before = vec![0; 1024 * 1024 * 4];
        let mut after = before.clone();
        for y in 256..768 {
            for x in [0, 1023] {
                after[(y * 1024 + x) * 4] = 1;
            }
        }
        let regions = || redraw_regions(1024, 1024, &before, &after);
        assert_eq!(regions().len(), 2);
        // Only the last row of the paint bridges the whole gap.
        after[767 * 4096..768 * 4096].fill(1);
        assert_eq!(redraw_regions(1024, 1024, &before, &after).len(), 1);
        after[767 * 4096 + 4..768 * 4096 - 4].fill(0);
        after[0] = 1;
        assert_eq!(redraw_regions(1024, 1024, &before, &after).len(), 3);
        after[1024 * 4096 - 1] = 1;
        let regions = redraw_regions(1024, 1024, &before, &after);
        assert_eq!(regions.len(), 3);
        assert_eq!(regions[1].width, 1024);
    }

    #[test]
    fn distant_redraws_share_a_batch_and_keep_damage_beyond_the_split_limit() {
        const W: usize = 1024;
        const H: usize = 993;
        let old = [4, 11, 17, 255].repeat(W * H);
        let mut frame = old.clone();
        // Four groups. The first two are small enough to use the glyph
        // cache. The last one reaches the bottom of a partial tile.
        for (left, top, w, h) in [
            (901, 8, 32, 16),
            (72, 152, 32, 16),
            (41, 350, 721, 280),
            (1, H - 17, 200, 17),
        ] {
            for row in frame
                .as_chunks_mut::<{ W * 4 }>()
                .0
                .iter_mut()
                .skip(top)
                .take(h)
            {
                row[4 * left..4 * (left + w)]
                    .as_chunks_mut::<4>()
                    .0
                    .fill([42, 11, 71, 255]);
            }
        }
        let mut body = Body::prepare(
            4,
            Update {
                bitmap: Some(trial_bitmap(150_000)),
                ..Default::default()
            },
        )
        .unwrap();
        let count = body.prefer_clear(4, (W as u16, H as u16), &frame, &old, 254);
        assert_eq!(count, 3);
        let mut raw = Vec::new();
        Decompressor::new()
            .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut raw)
            .unwrap();
        let mut cursor = ironrdp_core::ReadCursor::new(&raw);
        let mut decoder = ironrdp_graphics::clearcodec::ClearCodecDecoder::new();
        let mut replay = old;
        for i in 0..count {
            let GfxPdu::WireToSurface1(pdu) = ironrdp_core::decode_cursor(&mut cursor).unwrap()
            else {
                panic!()
            };
            assert_eq!(pdu.bitmap_data[1], 254u8.wrapping_add(i as u8));
            let r = pdu.destination_rectangle;
            let width = r.right - r.left;
            let decoded = decoder
                .decode(&pdu.bitmap_data, width, r.bottom - r.top)
                .unwrap();
            for (y, line) in decoded.chunks_exact(usize::from(width) * 4).enumerate() {
                let start = ((usize::from(r.top) + y) * W + usize::from(r.left)) * 4;
                replay[start..start + line.len()].copy_from_slice(line);
            }
        }
        assert!(cursor.is_empty());
        assert!(replay == frame);
    }

    #[test]
    fn separated_rectangles_share_the_pixel_and_run_limits() {
        let old = [0, 0, 0, 255].repeat(2000 * 1300);
        let mut frame = old.clone();
        let mut body = Body::prepare(
            4,
            Update {
                bitmap: Some(trial_bitmap(130_000)),
                ..Default::default()
            },
        )
        .unwrap();
        let original = encode_vec(&*body.commands[0]).unwrap();
        for y in (0..501).chain(800..1300) {
            frame[y * 8000..(y + 1) * 8000].fill(255);
        }
        assert_eq!(body.prefer_clear(4, (2000, 1300), &frame, &old, 1), 0);
        // Each rectangle alone fits the run limit. Together they exceed it.
        frame.copy_from_slice(&old);
        for y in (0..61).chain(800..861) {
            for (x, pixel) in frame[y * 8000..(y + 1) * 8000]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                pixel[0] = 1 + (x % 2) as u8;
            }
        }
        assert_eq!(body.prefer_clear(4, (2000, 1300), &frame, &old, 1), 0);
        assert_eq!(encode_vec(&*body.commands[0]).unwrap(), original);
    }

    #[test]
    fn redraw_limits_the_changed_bounds_to_two_million_pixels() {
        let old = [0, 0, 0, 255].repeat(2001 * 1000);
        let mut frame = [1, 2, 3, 255].repeat(2001 * 1000);
        let mut body = Body::prepare(
            4,
            Update {
                bitmap: Some(trial_bitmap(70_000)),
                ..Default::default()
            },
        )
        .unwrap();
        let saved = encode_vec(&*body.commands[0]).unwrap();
        let mut represented = None;
        assert_eq!(
            body.prefer_lossless(4, (2001, 1000), &frame, Some(&old), 0, &mut represented),
            0
        );
        assert!(represented.is_none());
        for row in frame.as_chunks_mut::<{ 2001 * 4 }>().0 {
            row[2000 * 4..].copy_from_slice(&[0, 0, 0, 255]);
        }
        assert_eq!(encode_vec(&*body.commands[0]).unwrap(), saved);
        assert_eq!(body.prefer_clear(4, (2001, 1000), &frame, &old, 1), 1);
    }

    #[test]
    fn clear_redraw_falls_back_and_stamps_the_requested_sequence() {
        let mut body = Body::prepare(
            5,
            Update {
                bitmap: Some(vec![1; 2000]),
                ..Default::default()
            },
        )
        .unwrap();
        let frame = [32, 40, 100, 255].repeat(512 * 512);
        let old = vec![0; frame.len()];
        assert_eq!(body.prefer_clear(5, (512, 512), &frame, &old, 1), 0);
        let mut client = Decompressor::new();
        let raw = [45, 123, 154, 255, 75, 125, 10, 255].repeat(512 * 256);
        for seq in [255, 0, 1] {
            let original = wrap(bitmap(5, vec![2; 150000]), false).unwrap();
            body.commands = vec![original];
            let size = body.bytes();
            assert_eq!(body.prefer_clear(5, (512, 512), &raw, &old, seq), 0);
            assert_eq!(body.bytes(), size);
            assert_eq!(body.prefer_clear(5, (512, 512), &frame, &old, seq), 1);
            let mut decoded = Vec::new();
            client
                .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut decoded)
                .unwrap();
            let mut data = ClearCodecEncoder::new().encode(&frame, 512, 512);
            data[1] = seq;
            let expected = GfxPdu::WireToSurface1(WireToSurface1Pdu {
                surface_id: 5,
                codec_id: Codec1Type::ClearCodec,
                pixel_format: PixelFormat::XRgb,
                destination_rectangle: ExclusiveRectangle {
                    left: 0,
                    top: 0,
                    right: 512,
                    bottom: 512,
                },
                bitmap_data: data,
            });
            assert_eq!(decoded, encode_vec(&expected).unwrap());
        }
    }

    #[test]
    fn large_update_matches_the_original_pdu_after_arbitrary_history() {
        let mut client = Decompressor::new();
        let mut decoded = Vec::new();
        for size in [3000, 164000, 82000] {
            let data: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
            let expected = encode_vec(&bitmap(5, data.clone())).unwrap();
            let body = Body::prepare(
                5,
                Update {
                    bitmap: Some(data),
                    ..Default::default()
                },
            )
            .unwrap();
            if size > 65536 {
                assert!(body.bytes() < size / 2);
            }
            decoded.clear();
            client
                .decompress(&encode_vec(&*body.commands[0]).unwrap(), &mut decoded)
                .unwrap();
            assert_eq!(decoded.len(), expected.len());
            assert!(decoded == expected);
        }
    }

    #[test]
    fn unexpected_envelope_cannot_send_an_empty_bitmap() {
        let body = Body::prepare(
            1,
            Update {
                bitmap: Some(vec![0; 30]),
                ..Default::default()
            },
        )
        .unwrap();
        let mut batch = vec![
            wrap(bitmap(1, vec![]), false).unwrap(),
            wrap(bitmap(2, vec![]), false).unwrap(),
            wrap(bitmap(1, vec![]), false).unwrap(),
        ];
        assert!(body.install(&mut batch).is_err());
    }
}

// Replay the 1192x788 synthetic AppKit panel, rendered offscreen or through
// ScreenCaptureKit. ARGB in memory, converted to BGRA below.
#[cfg(test)]
#[test]
#[ignore = "requires MACRDP_MOTION_FIXTURES pointing at the synthetic scroll panel"]
fn progressive_motion_replay() {
    use crate::progressive::{encode, encode_update, Motion};
    use std::time::Instant;
    let dir = std::path::PathBuf::from(std::env::var_os("MACRDP_MOTION_FIXTURES").unwrap());
    let frame = |n: usize| {
        let mut pixels = std::fs::read(dir.join(format!("frame-{n}.bgra"))).unwrap();
        assert_eq!(pixels.len(), 1192 * 788 * 4);
        for p in pixels.as_chunks_mut::<4>().0 {
            assert_eq!(p[0], 255);
            p.reverse();
        }
        pixels
    };
    for (i, j) in [
        (24, 25),
        (24, 26),
        (24, 28),
        (24, 32),
        (24, 36),
        (25, 24),
        (24, 18),
    ] {
        let a = frame(i);
        let b = frame(j);
        let normal = encode(1192, 788, &b, Some(&a), 1).unwrap().unwrap();
        let original = wrap(bitmap(0, normal), false).unwrap().size();
        let start = Instant::now();
        let update = encode_update(1192, 788, &b, Some(&a), 1, Some(Motion::default())).unwrap();
        if (i, j) == (24, 25) {
            use ironrdp_pdu::codecs::rfx::progressive::{
                decode_progressive_stream, ProgressiveBlock, ProgressiveTile,
            };
            let blocks = decode_progressive_stream(update.bitmap.as_ref().unwrap()).unwrap();
            let ProgressiveBlock::Region(region) = &blocks[1] else {
                panic!("missing scroll region")
            };
            assert_eq!(region.quant_vals.len(), 2);
            assert!(region
                .tiles
                .iter()
                .all(|tile| matches!(tile,ProgressiveTile::Simple(t) if t.quant_idx_y==0)));
            assert!(region.tiles.iter().any(|tile|matches!(tile,ProgressiveTile::Simple(t) if t.quant_idx_cb==1 || t.quant_idx_cr==1)));
        }
        let copies = update.copies.len();
        let residual = update.bitmap.as_ref().map_or(0, Vec::len);
        let body = Body::prepare(0, update).unwrap();
        let elapsed = start.elapsed();
        let sent = body.bytes();
        println!("{i}->{j}: raw={original} copies={copies} residual={residual} wrapped={sent} elapsed={elapsed:?}");
        assert!(sent <= original);
        if j != 18 {
            assert!(sent < original / 2);
        }
    }

    // Carry the actual copy origins through a forward and reverse sequence.
    let mut previous = frame(24);
    let mut reference = None;
    let mut total = 0;
    let mut optimized = 0;
    let mut seq = 0u8;
    let mut baseline = 0;
    for (i, j) in [25, 26, 28, 32, 36, 32, 28, 26, 25, 24]
        .into_iter()
        .enumerate()
    {
        let next = frame(j);
        let normal = encode(1192, 788, &next, Some(&previous), 1)
            .unwrap()
            .unwrap();
        baseline += wrap(bitmap(0, normal), false).unwrap().size();
        let mut update = encode_update(
            1192,
            788,
            &next,
            Some(&previous),
            i as u32 + 1,
            Some(Motion {
                represented: reference.as_deref(),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(!update.copies.is_empty(), "no scroll copies on step {i}");
        reference = update.represented.take();
        if let Some(pixels) = &reference {
            assert!(pixels.iter().zip(&next).all(|(a, b)| a.abs_diff(*b) <= 12));
        }
        let mut body = Body::prepare(0, update).unwrap();
        total += body.bytes();
        let count = body.prefer_repairs(0, (1192, 788), &next, seq);
        seq = seq.wrapping_add(count as u8);
        optimized += body.bytes();
        previous = next;
    }
    println!("round trip: raw={baseline} wrapped={total}");
    println!("after repairs: {optimized}, lossless rectangles={seq}");
    assert!(optimized <= total);
    assert!(total < baseline / 2);

    let a = frame(24);
    let b = frame(18);
    let mut partial = b.clone();
    for y in 0..788 {
        let left = y * 1192 * 4..(y * 1192 + 576) * 4;
        partial[left.clone()].copy_from_slice(&a[left]);
    }
    let raw = encode(1192, 788, &partial, Some(&b), 2).unwrap().unwrap();
    let update = encode_update(
        1192,
        788,
        &partial,
        Some(&b),
        2,
        Some(Motion {
            saved: Some((1, &a)),
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(update.bitmap.is_none());
    assert!(update.copies.iter().all(|c| c.source_surface_id == 1));
    let mut body = Body::prepare(0, update).unwrap();
    body.save_first(0, 2, 1192, 788).unwrap();
    println!(
        "half window: raw={} wrapped={}",
        wrap(bitmap(0, raw), false).unwrap().size(),
        body.bytes()
    );
    assert!(body.bytes() < 1024);
    for changed in [false, true] {
        let mut target = a.clone();
        if changed {
            target[0] = 91;
        }
        let update = encode_update(
            1192,
            788,
            &target,
            Some(&b),
            2,
            Some(Motion {
                saved: Some((1, &a)),
                ..Default::default()
            }),
        )
        .unwrap();
        assert_eq!(update.copies.len(), 1);
        assert_eq!(update.copies[0].source_surface_id, 1);
        assert_eq!(update.bitmap.is_some(), changed);
        let mut body = Body::prepare(0, update).unwrap();
        body.save_first(0, 2, 1192, 788).unwrap();
        println!("switch back, overlay={changed}, wrapped={}", body.bytes());
        assert!(body.bytes() < 4096);
    }
}
