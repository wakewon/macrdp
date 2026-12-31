//! Bounded ZGFX search within one Progressive PDU or ClearCodec batch.
//!
//! Only reference earlier bytes in this batch. A capture can be superseded
//! before enqueue, and other graphics commands can occupy the same channel.
//! The decoder records raw segments too, so a later segment may still refer
//! to an earlier one even if compression did not shrink it.
//!
//! Wire format and coding tables: MS-RDPEGFX 3.1.9.1.2 and the RDP 8.0
//! decompressor at https://learn.microsoft.com/openspecs/windows_protocols/ms-rdpegfx/90d01be7-043f-49c6-be77-9aaa8eb6b4e0

use ironrdp_graphics::zgfx;

const SEGMENT: usize = u16::MAX as usize;
const MAX_INPUT: usize = 1024 * 1024;
const RAW: u8 = 0x04;
const COMPRESSED: u8 = 0x24;

/// Progressive already entropy-codes tiles. Sample the middle to avoid
/// taking a flat title bar as evidence for compressing the whole bitmap.
pub(super) fn progressive(data: &[u8]) -> Option<Vec<u8>> {
    const SAMPLE: usize = 8192;
    if !(super::LARGE..=MAX_INPUT).contains(&data.len()) {
        return None;
    }
    let mid = data.len() / 2;
    let probe = pack(&data[mid..mid + SAMPLE]);
    (probe.len() * 10 < SAMPLE * 9).then(|| pack(data))
}

/// Keep the existing codec for small commands and for payloads outside
/// the search budget. At most 256 KiB of heads and 4 MiB of links.
pub(super) fn clear(data: &[u8]) -> Option<Vec<u8>> {
    if !(16 * 1024..=MAX_INPUT).contains(&data.len()) {
        return zgfx::compress_and_wrap_egfx(
            data,
            &mut zgfx::Compressor::new(),
            zgfx::CompressionMode::Auto,
        )
        .ok();
    }
    Some(pack(data))
}

fn pack(data: &[u8]) -> Vec<u8> {
    debug_assert!(data.len() <= MAX_INPUT);
    let index = Index::new(data);
    if data.len() <= SEGMENT {
        let bytes = index.segment(data, 0);
        return if bytes.len() < data.len() {
            zgfx::wrap_compressed(&bytes)
        } else {
            zgfx::wrap_uncompressed(data)
        };
    }

    let mut out = Vec::new();
    out.push(0xe1); // ZGFX_SEGMENTED_MULTIPART
    out.extend_from_slice(&(data.len().div_ceil(SEGMENT) as u16).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    // Every segment reads the same immutable history. Only the final
    // assembly has to observe wire order. Fall back to the serial loop
    // if a worker fails before the result is published.
    let starts: Vec<_> = (0..data.len()).step_by(SEGMENT).collect();
    let workers = crate::progressive::CPUS.saturating_sub(4).clamp(1, 6);
    if workers > 1 {
        let parts = crate::progressive::parallel_chunks(&starts, workers, true, |chunk| {
            let mut bytes = Vec::new();
            index.write_segments(data, chunk, &mut bytes);
            Ok(bytes)
        });
        if let Ok(parts) = parts {
            for part in parts {
                out.extend_from_slice(&part);
            }
            return out;
        }
    }
    index.write_segments(data, &starts, &mut out);
    out
}

// Each list is newest first. Positions are one-based so zero is empty.
// A hash collision only costs a comparison. Always verify all four bytes.
struct Index {
    links: Vec<u32>,
}

#[derive(Default, Copy, Clone)]
struct Match {
    gain: u32,
    len: usize,
    distance: usize,
}

fn key(data: &[u8], at: usize) -> usize {
    let bytes = data[at..at + 4].try_into().unwrap();
    (u32::from_le_bytes(bytes).wrapping_mul(2_654_435_761) >> 16) as usize
}

impl Index {
    // Every consumed position is indexed, even inside a match or a raw
    // segment. Four-byte keys may not straddle the segment boundary.
    fn new(data: &[u8]) -> Self {
        let mut heads = vec![0; 1 << 16];
        let mut links = Vec::with_capacity(data.len());
        for chunk in data.chunks(SEGMENT) {
            for pos in 0..chunk.len().saturating_sub(3) {
                let head = &mut heads[key(chunk, pos)];
                links.push(*head);
                *head = links.len() as u32;
            }
            links.extend(std::iter::repeat_n(0, chunk.len().min(3)));
        }
        Self { links }
    }

    fn write_segments(&self, data: &[u8], starts: &[usize], out: &mut Vec<u8>) {
        for &start in starts {
            let end = (start + SEGMENT).min(data.len());
            let raw = &data[start..end];
            let bytes = self.segment(&data[..end], start);
            let (flags, body) = if bytes.len() < raw.len() {
                (COMPRESSED, bytes.as_slice())
            } else {
                (RAW, raw)
            };
            // The segment size includes its flags byte.
            out.extend_from_slice(&(1 + body.len() as u32).to_le_bytes());
            out.push(flags);
            out.extend_from_slice(body);
        }
    }

    fn best(&self, data: &[u8], at: usize, lookahead: bool) -> Match {
        let mut best = Match::default();
        if at + 4 > data.len() {
            return best;
        }
        let mut entry = self.links[at];
        // Lazy matching runs before the preceding byte is indexed. Skip it
        // before charging the twelve comparisons, including on a hash collision.
        if lookahead && entry != 0 && entry as usize == at {
            entry = self.links[at - 1];
        }
        for _ in 0..12 {
            if entry == 0 {
                break;
            }
            let from = entry as usize - 1;
            entry = self.links[from];
            if data[from..from + 4] != data[at..at + 4] {
                continue;
            }

            // An overlapping match repeats the bytes at this distance.
            let mut len = 4;
            while at + len + 8 <= data.len()
                && data[from + len..from + len + 8] == data[at + len..at + len + 8]
            {
                len += 8;
            }
            while at + len < data.len() && data[from + len] == data[at + len] {
                len += 1;
            }
            let distance = at - from;
            let (_, bits) = distance_code(distance);
            // Estimate literal cost at eight bits per byte. Shorter
            // distances can be worth more than a slightly longer match.
            let gain = (len as u32 * 8).saturating_sub(bits + 2 * len.ilog2());
            if gain > best.gain {
                best = Match {
                    gain,
                    len,
                    distance,
                };
            }
            if len >= 64 {
                break;
            }
        }
        best
    }

    fn segment(&self, data: &[u8], start: usize) -> Vec<u8> {
        let mut bits = Bits {
            bytes: Vec::with_capacity(data.len() - start),
            ..Bits::default()
        };
        let mut at = start;
        while at < data.len() {
            let found = self.best(data, at, false);
            // Spend a literal to avoid hiding a better match one byte later.
            let take = found.len >= 4
                && (found.len > 16 || self.best(data, at + 1, true).gain <= found.gain + 5);
            let next = if take {
                bits.put(distance_code(found.distance));
                let n = found.len as u32;
                // For n >= 4, k-1 ones, a zero, then the low k bits of n.
                let k = n.ilog2();
                bits.put(((1 << (2 * k)) - (2 << k) + (n - (1 << k)), 2 * k));
                at + found.len
            } else {
                bits.put(literal_code(data[at]));
                at + 1
            };
            at = next;
        }
        bits.finish()
    }
}

// Only the distance classes reachable within MAX_INPUT are needed.
fn distance_code(distance: usize) -> (u32, u32) {
    debug_assert!((1..=MAX_INPUT).contains(&distance));
    let (prefix, base, extra, width) = match distance {
        0..32 => (17, 0, 5, 5),
        32..160 => (18, 32, 7, 5),
        160..672 => (19, 160, 9, 5),
        672..1696 => (20, 672, 10, 5),
        1696..5792 => (21, 1696, 12, 5),
        5792..22176 => (44, 5792, 14, 6),
        22176..54944 => (45, 22176, 15, 6),
        54944..317088 => (92, 54944, 18, 7),
        _ => (93, 317088, 20, 7),
    };
    ((prefix << extra) + (distance - base) as u32, extra + width)
}

fn literal_code(x: u8) -> (u32, u32) {
    let b = u32::from(x);
    match x {
        0..=1 => (24 + b, 5),
        2..=3 => (50 + b, 6),
        255 => (54, 6),
        4..=11 => (106 + b, 7),
        58..=64 => (60 + b, 7),
        128 => (125, 7),
        12 => (252, 8),
        56..=57 => (197 + b, 8),
        102 => (255, 8),
        _ => (b, 9),
    }
}

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    pending: u64,
    used: u32,
}
impl Bits {
    fn put(&mut self, (value, width): (u32, u32)) {
        debug_assert!(width <= 30 && value < (1 << width));
        self.pending = (self.pending << width) | u64::from(value);
        self.used += width;
        while self.used >= 8 {
            self.used -= 8;
            self.bytes.push((self.pending >> self.used) as u8);
        }
    }
    fn finish(mut self) -> Vec<u8> {
        let pad = (8 - self.used) % 8;
        self.put((0, pad));
        self.bytes.push(pad as u8);
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironrdp_graphics::zgfx::Decompressor;

    fn decode(client: &mut Decompressor, packed: &[u8], expected: &[u8]) {
        let mut decoded = Vec::new();
        client.decompress(packed, &mut decoded).unwrap();
        assert_eq!(expected.len(), decoded.len());
        assert!(expected == decoded);
    }

    fn noise(n: usize) -> Vec<u8> {
        let mut x = 0x67a1_18efu32;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    #[test]
    fn lazy_match_ignores_the_byte_being_considered() {
        let data = b"AAAABAAAAAAAAAAAAAAAAA";
        let index = Index::new(data);
        let lazy = index.best(data, 6, true);
        assert_eq!((lazy.distance, lazy.len), (6, 4));
        let direct = index.best(data, 6, false);
        assert_eq!((direct.distance, direct.len), (1, data.len() - 6));
    }

    #[test]
    fn lazy_search_keeps_the_twelfth_candidate_after_a_collision() {
        // The pending 5:(q and following :(qM share a bucket. The only
        // long match is twelve links back *after* skipping that literal.
        let tail = b":(qMabcdefghijklmnopqrstuvwxyz0";
        let mut data = tail.to_vec();
        for i in 0..11 {
            data.extend_from_slice(b"5:(q");
            data.push(i);
        }
        data.push(b'5');
        let at = data.len();
        data.extend_from_slice(tail);
        assert_eq!(key(&data, at - 1), key(&data, at));
        let found = Index::new(&data).best(&data, at, true);
        assert_eq!((found.distance, found.len), (at, tail.len()));

        // Produced by the previous streaming index at f66ac37.
        let expected = [
            224, 36, 236, 40, 56, 147, 76, 38, 35, 25, 144, 203, 254, 103, 52, 26, 77, 70, 179, 97,
            180, 220, 111, 56, 28, 78, 71, 51, 161, 212, 236, 119, 60, 30, 79, 67, 1, 175, 97, 65,
            199, 17, 44, 102, 37, 141, 34, 88, 214, 37, 141, 209, 44, 111, 137, 99, 132, 75, 28,
            98, 88, 229, 18, 199, 56, 150, 58, 13, 123, 73, 191, 112, 3,
        ];
        assert_eq!(pack(&data), expected);
    }

    #[test]
    fn four_byte_keys_never_straddle_a_segment_boundary() {
        let mut data = vec![0; SEGMENT - 3];
        data.extend_from_slice(b"AAAAAAAA");
        let index = Index::new(&data);
        assert_eq!(index.best(&data, SEGMENT, false).len, 0);
        assert_eq!(index.best(&data, SEGMENT + 1, false).distance, 1);
    }

    #[test]
    fn literals_and_every_padding_width() {
        let mut client = Decompressor::new();
        for extra in 0..8 {
            let data: Vec<u8> = (0..=255).chain(std::iter::repeat_n(30, extra)).collect();
            let mut bits = Bits::default();
            for &x in &data {
                bits.put(literal_code(x));
            }
            decode(&mut client, &zgfx::wrap_compressed(&bits.finish()), &data);
        }
    }

    #[test]
    fn all_reachable_distance_classes() {
        let data = noise(MAX_INPUT);
        for offset in [
            1, 2, 31, 32, 159, 160, 671, 672, 1695, 1696, 5791, 5792, 22175, 22176, 54943, 54944,
            317087, 317088, MAX_INPUT,
        ] {
            let mut client = Decompressor::new();
            let prefix = &data[..offset];
            decode(&mut client, &zgfx::wrap_uncompressed(prefix), prefix);
            let mut bits = Bits::default();
            bits.put(distance_code(offset));
            bits.put((0b1000, 4)); // Four bytes, including overlap at distances 1 and 2.
            let expected: Vec<_> = prefix.iter().copied().cycle().take(4).collect();
            decode(
                &mut client,
                &zgfx::wrap_compressed(&bits.finish()),
                &expected,
            );
        }
    }

    #[test]
    fn progressive_skips_noise_and_limits_work_to_one_mib() {
        assert!(progressive(&noise(128 * 1024)).is_none());
        assert!(progressive(&vec![42; super::super::LARGE - 1]).is_none());
        assert!(progressive(&vec![42; MAX_INPUT + 1]).is_none());
        let mut client = Decompressor::new();
        for size in [super::super::LARGE, SEGMENT, SEGMENT + 1, MAX_INPUT] {
            let mut data = noise(size);
            let mid = size / 2;
            data[mid..mid + 8192].fill(0);
            let packed = progressive(&data).unwrap();
            assert!(packed.len() <= zgfx::wrap_uncompressed(&data).len());
            decode(&mut client, &packed, &data);
        }
    }

    #[test]
    fn overlapping_runs_and_segment_edges_after_unrelated_data() {
        let mut client = Decompressor::new();
        let mut lengths = vec![
            1,
            2,
            3,
            4,
            5,
            16 * 1024 - 1,
            16 * 1024,
            SEGMENT - 1,
            SEGMENT,
            SEGMENT + 1,
            SEGMENT * 2 + 3,
            MAX_INPUT,
        ];
        for k in 2..=15 {
            lengths.extend([1 << k, (1 << k) + 1, (1 << k) + 2]);
        }
        for n in lengths {
            let data = vec![n as u8; n];
            let packed = pack(&data);
            assert!(packed.len() <= zgfx::wrap_uncompressed(&data).len());
            decode(&mut client, &packed, &data);
            if n >= 128 {
                assert!(packed.len() < n / 2);
            }
        }
    }

    #[test]
    fn multipart_payload_matches_sequential_segment_order() {
        let mut data = noise(SEGMENT);
        data.extend_from_within(..);
        data.extend_from_within(..);
        data.extend_from_slice(b"AAAABAAAAAAAAAAAAAAAAA");
        let starts: Vec<_> = (0..data.len()).step_by(SEGMENT).collect();
        let mut expected = Vec::new();
        Index::new(&data).write_segments(&data, &starts, &mut expected);
        let packed = pack(&data);
        assert_eq!(&packed[7..], expected);
        decode(&mut Decompressor::new(), &packed, &data);
    }

    #[test]
    fn uncompressed_segment_is_available_to_the_next_segment() {
        let mut data = noise(SEGMENT);
        data.extend_from_within(..);
        data.extend_from_slice(&[0xde, 0xad, 0xbe]);
        let packed = clear(&data).unwrap();
        assert_eq!(packed[0], 0xe1);
        assert_eq!(packed[11], RAW);
        assert_eq!(packed[11 + 5 + SEGMENT], COMPRESSED);
        assert!(packed.len() < SEGMENT + 128);
        decode(&mut Decompressor::new(), &packed, &data);
    }

    #[test]
    fn fresh_dictionary_after_discard_and_history_wrap() {
        let mut client = Decompressor::new();
        for n in [
            SEGMENT - 1,
            SEGMENT,
            SEGMENT + 1,
            154_000,
            MAX_INPUT,
            MAX_INPUT,
            MAX_INPUT + 1,
        ] {
            let mut data = noise(n);
            for row in data.chunks_mut(71).skip(1).step_by(2) {
                row.fill(23);
            }
            let _dropped = clear(&data).unwrap();
            data.reverse();
            let packed = clear(&data).unwrap();
            assert!(packed.len() <= zgfx::wrap_uncompressed(&data).len());
            decode(&mut client, &packed, &data);
        }
    }
}
