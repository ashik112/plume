//! DEFLATE (RFC 1951) inside a zlib wrapper (RFC 1950), plus the CRC-32 and
//! Adler-32 checksums that PNG needs.
//!
//! Compressor: LZ77 over a 32 KiB window with hash chains and zlib-style lazy
//! matching, tuned like zlib level 6 (chain 128, lazy 16, good 8, nice 128).
//! Matches and literals are buffered per block; each block is then written as
//! dynamic Huffman, fixed Huffman or stored, whichever costs the fewest bits.
//! Large inputs are compressed pigz-style: fixed-size chunks on several
//! threads, each primed with the 32 KiB before it, joined by sync flushes.
//! Output is deterministic: the same input always gives the same bytes, on
//! any number of threads.
//!
//! Decompressor: a full inflate (stored, fixed and dynamic blocks) where every
//! read and every back-reference is bounds-checked, so corrupt input returns
//! `Err` and never panics. [`zlib_decompress_limited`] also caps the output
//! size, which decoders of untrusted files should use against zip bombs.

// ---------------------------------------------------------------------------
// Checksums
// ---------------------------------------------------------------------------

/// Slicing-by-8 tables: `T[k][b]` is the CRC of byte `b` followed by `k` zero
/// bytes, which lets the hot loop fold eight input bytes per step.
static CRC_TABLES: [[u32; 256]; 8] = make_crc_tables();

const fn make_crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut s = 1;
        while s < 8 {
            let p = t[s - 1][i];
            t[s][i] = (p >> 8) ^ t[0][(p & 0xFF) as usize];
            s += 1;
        }
        i += 1;
    }
    t
}

/// CRC-32 (ISO 3309 / PNG / zlib polynomial) of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    crc32_update(0, data)
}

/// Continues a CRC-32: `crc32_update(crc32(a), b) == crc32(a ++ b)`.
pub fn crc32_update(crc: u32, data: &[u8]) -> u32 {
    let t = &CRC_TABLES;
    let mut c = !crc;
    let mut chunks = data.chunks_exact(8);
    for ch in &mut chunks {
        let lo = c ^ u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
        c = t[7][(lo & 0xFF) as usize]
            ^ t[6][((lo >> 8) & 0xFF) as usize]
            ^ t[5][((lo >> 16) & 0xFF) as usize]
            ^ t[4][(lo >> 24) as usize]
            ^ t[3][ch[4] as usize]
            ^ t[2][ch[5] as usize]
            ^ t[1][ch[6] as usize]
            ^ t[0][ch[7] as usize];
    }
    for &b in chunks.remainder() {
        c = t[0][((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// Adler-32 checksum of `data` (the zlib trailer).
pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    // 5552 is the largest n for which the running sums cannot overflow u32.
    const NMAX: usize = 5552;
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(NMAX) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

// ---------------------------------------------------------------------------
// Shared DEFLATE tables
// ---------------------------------------------------------------------------

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
/// Order in which code-length code lengths are sent in a dynamic header.
const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Match length (3..=258) to length code index (0..=28).
static LEN_CODE: [u8; 259] = make_len_code();

const fn make_len_code() -> [u8; 259] {
    let mut t = [0u8; 259];
    let mut c = 0;
    while c < 28 {
        let mut l = LEN_BASE[c] as usize;
        let end = l + (1 << LEN_EXTRA[c]);
        while l < end && l < 259 {
            t[l] = c as u8;
            l += 1;
        }
        c += 1;
    }
    // 258 has its own zero-extra-bit code even though code 27 could express it.
    t[258] = 28;
    t
}

/// Distance (1..=32768) to distance code index (0..=29).
#[inline]
fn dist_code(dist: usize) -> usize {
    let d = (dist - 1) as u32;
    if d < 4 {
        d as usize
    } else {
        // Two codes per power of two: the top bit picks the pair, the next
        // bit picks the member.
        let nb = 31 - d.leading_zeros();
        (2 * nb + ((d >> (nb - 1)) & 1)) as usize
    }
}

/// Code lengths of the fixed Huffman code (RFC 1951 section 3.2.6).
static FIXED_LIT_LENS: [u8; 288] = {
    let mut t = [8u8; 288];
    let mut i = 144;
    while i < 256 {
        t[i] = 9;
        i += 1;
    }
    while i < 280 {
        t[i] = 7;
        i += 1;
    }
    t
};
static FIXED_DIST_LENS: [u8; 30] = [5; 30];

// ---------------------------------------------------------------------------
// Compressor
// ---------------------------------------------------------------------------

const WINDOW: usize = 1 << 15;
const WMASK: usize = WINDOW - 1;
const HASH_BITS: u32 = 15;
const HASH_SIZE: usize = 1 << HASH_BITS;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
/// zlib level 6 parameters.
const MAX_CHAIN: u32 = 128;
const GOOD_LENGTH: usize = 8;
const NICE_LENGTH: usize = 128;
const MAX_LAZY: usize = 16;
/// A 3-byte match this far back costs more bits than three literals.
const TOO_FAR: usize = 4096;
/// Symbols buffered per block (zlib's default lit_bufsize - 1).
const SYM_BUF: usize = 16383;
/// Empty hash-chain slot. Positions are stored as u32: the matcher only ever
/// sees one chunk plus its 32 KiB dictionary, or an input below `PAR_MIN`.
const NO_POS: u32 = u32::MAX;
/// Inputs at least this long are compressed in chunks (on several threads);
/// shorter ones in one piece, exactly as a single-threaded zlib would.
const PAR_MIN: usize = 512 * 1024;
/// Chunk length for chunked compression (pigz's default block size). Fixed,
/// so the output does not depend on the machine's thread count.
const PAR_CHUNK: usize = 128 * 1024;

/// Compresses `data` into a zlib stream (header 78 9C, deflate data, Adler-32).
/// Inputs of `PAR_MIN` bytes or more use all available threads.
pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    if data.len() >= PAR_MIN {
        return zlib_compress_chunked(data, crate::render::fx::threads());
    }
    let mut w = BitWriter::with_capacity(data.len() / 3 + 64);
    w.out.extend_from_slice(&[0x78, 0x9C]);
    deflate(data, 0, &mut w, true);
    w.align();
    w.out.extend_from_slice(&adler32(data).to_be_bytes());
    w.out
}

/// pigz-style zlib stream: `data` is cut into `PAR_CHUNK`-byte chunks that
/// are deflated independently on up to `threads` threads. Each chunk may
/// refer back into the 32 KiB before it (used as a preset dictionary, not
/// emitted), every chunk but the last ends on a byte boundary with an empty
/// stored block, and only the last block of the last chunk is final, so the
/// pieces concatenate into one valid stream. The bytes are the same for any
/// `threads`.
fn zlib_compress_chunked(data: &[u8], threads: usize) -> Vec<u8> {
    let n = data.len().div_ceil(PAR_CHUNK).max(1);
    let compress = |i: usize| -> Vec<u8> {
        let start = i * PAR_CHUNK;
        let end = (start + PAR_CHUNK).min(data.len());
        let base = start.saturating_sub(WINDOW);
        let mut w = BitWriter::with_capacity((end - start) / 3 + 64);
        deflate(&data[base..end], start - base, &mut w, i + 1 == n);
        w.align();
        w.out
    };
    let threads = threads.clamp(1, n);
    let mut parts: Vec<Vec<u8>> = vec![Vec::new(); n];
    let adler = if threads == 1 {
        for (i, p) in parts.iter_mut().enumerate() {
            *p = compress(i);
        }
        adler32(data)
    } else {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let next = AtomicUsize::new(0);
        let mode = crate::fpmode::current();
        std::thread::scope(|s| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    s.spawn(|| {
                        mode.apply();
                        let mut done = Vec::new();
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            if i >= n {
                                break done;
                            }
                            done.push((i, compress(i)));
                        }
                    })
                })
                .collect();
            let adler = adler32(data);
            for h in workers {
                for (i, part) in h.join().expect("deflate worker panicked") {
                    parts[i] = part;
                }
            }
            adler
        })
    };
    let total: usize = parts.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(total + 6);
    out.extend_from_slice(&[0x78, 0x9C]);
    for p in &parts {
        out.extend_from_slice(p);
    }
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

/// LSB-first bit packer.
struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    nbits: u32,
}

impl BitWriter {
    fn with_capacity(n: usize) -> Self {
        BitWriter { out: Vec::with_capacity(n), buf: 0, nbits: 0 }
    }

    /// Appends the low `n` bits of `bits` (n <= 32).
    #[inline]
    fn put(&mut self, bits: u32, n: u32) {
        self.buf |= (bits as u64) << self.nbits;
        self.nbits += n;
        if self.nbits >= 32 {
            self.out.extend_from_slice(&(self.buf as u32).to_le_bytes());
            self.buf >>= 32;
            self.nbits -= 32;
        }
    }

    /// Pads with zero bits to the next byte boundary and flushes.
    fn align(&mut self) {
        while self.nbits > 0 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.nbits = self.nbits.saturating_sub(8);
        }
        self.buf = 0;
    }

    /// Total bits written so far, for stored-block padding estimates.
    fn bit_len(&self) -> u64 {
        self.out.len() as u64 * 8 + self.nbits as u64
    }
}

#[inline]
fn load64(d: &[u8], i: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&d[i..i + 8]);
    u64::from_le_bytes(b)
}

#[inline]
fn hash3(d: &[u8], p: usize) -> usize {
    let v = d[p] as u32 | (d[p + 1] as u32) << 8 | (d[p + 2] as u32) << 16;
    (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
}

/// Length of the common prefix of `d[a..]` and `d[b..]`, at most `max`.
/// Requires `a < b` and `b + max <= d.len()`.
#[inline]
fn common_len(d: &[u8], a: usize, b: usize, max: usize) -> usize {
    let mut n = 0;
    while n + 8 <= max {
        let x = load64(d, a + n) ^ load64(d, b + n);
        if x != 0 {
            return n + (x.trailing_zeros() / 8) as usize;
        }
        n += 8;
    }
    while n < max && d[a + n] == d[b + n] {
        n += 1;
    }
    n
}

/// Hash chains: `head[h]` is the latest position with hash `h`, and
/// `prev[p & WMASK]` the position before `p` with the same hash. Slots are
/// reused every 32 KiB, which is safe because the walk stops at positions
/// outside the window and requires strictly decreasing positions.
struct Matcher {
    head: Vec<u32>,
    prev: Vec<u32>,
}

impl Matcher {
    fn new() -> Self {
        Matcher { head: vec![NO_POS; HASH_SIZE], prev: vec![NO_POS; WINDOW] }
    }

    #[inline]
    fn insert(&mut self, d: &[u8], p: usize) {
        let h = hash3(d, p);
        self.prev[p & WMASK] = self.head[h];
        self.head[h] = p as u32;
    }

    /// Longest match for position `p` (already inserted) that beats
    /// `prev_len`. Returns `(len, dist)`, with `dist == 0` when none does.
    fn find(&self, d: &[u8], p: usize, prev_len: usize) -> (usize, usize) {
        let max_len = MAX_MATCH.min(d.len() - p);
        let mut best_len = prev_len;
        let mut best_dist = 0;
        if best_len >= max_len {
            return (0, 0);
        }
        let nice = NICE_LENGTH.min(max_len);
        // Like zlib: when we already hold a good match, search less.
        let mut chain = if prev_len >= GOOD_LENGTH { MAX_CHAIN >> 2 } else { MAX_CHAIN };
        let mut cand = self.prev[p & WMASK];
        while cand != NO_POS && (cand as usize) < p && p - cand as usize <= WINDOW && chain > 0 {
            let c = cand as usize;
            // Cheap reject: the byte that would extend the best match, then
            // the first byte, must both agree before a full compare.
            if d[c + best_len] == d[p + best_len] && d[c] == d[p] {
                let len = common_len(d, c, p, max_len);
                if len > best_len {
                    best_len = len;
                    best_dist = p - c;
                    if len >= nice {
                        break;
                    }
                }
            }
            let next = self.prev[c & WMASK];
            if next == NO_POS || next >= cand {
                break;
            }
            cand = next;
            chain -= 1;
        }
        if best_dist == 0 {
            (0, 0)
        } else {
            (best_len, best_dist)
        }
    }
}

/// Raw DEFLATE of `data[start..]` into `w`, using lazy matching like zlib's
/// `deflate_slow`: a match found at `p` is only taken after checking that
/// `p + 1` does not start a longer one. `data[..start]` (at most 32 KiB) is a
/// preset dictionary: matches may reach into it but it is not emitted. With
/// `last` the final block is marked final; otherwise an empty stored block
/// follows (zlib's sync flush), so the output stops on a byte boundary and
/// another chunk can be appended.
fn deflate(data: &[u8], start: usize, w: &mut BitWriter, last: bool) {
    let n = data.len();
    debug_assert!(n < NO_POS as usize && start <= n);
    let mut blocks = BlockWriter::new(data, start);
    let mut m = Matcher::new();
    for p in 0..start.min(n.saturating_sub(MIN_MATCH - 1)) {
        m.insert(data, p);
    }
    let mut pos = start;
    let mut prev_len = MIN_MATCH - 1;
    let mut prev_dist = 0;
    // True when the byte at pos - 1 has not been emitted yet.
    let mut pending = false;
    while pos < n {
        let mut cur_len = MIN_MATCH - 1;
        let mut cur_dist = 0;
        if pos + MIN_MATCH <= n {
            m.insert(data, pos);
            if prev_len < MAX_LAZY {
                let (len, dist) = m.find(data, pos, prev_len);
                if dist != 0 && !(len == MIN_MATCH && dist > TOO_FAR) {
                    cur_len = len;
                    cur_dist = dist;
                }
            }
        }
        if prev_len >= MIN_MATCH && cur_len <= prev_len {
            // The match starting at pos - 1 wins; it covers the pending byte.
            blocks.push_match(prev_len, prev_dist, w);
            let end = pos - 1 + prev_len;
            let ins_end = end.min(n.saturating_sub(MIN_MATCH - 1));
            for p in pos + 1..ins_end {
                m.insert(data, p);
            }
            pos = end;
            pending = false;
            prev_len = MIN_MATCH - 1;
        } else {
            if pending {
                blocks.push_literal(data[pos - 1], w);
            }
            pending = true;
            prev_len = cur_len;
            prev_dist = cur_dist;
            pos += 1;
        }
    }
    if pending {
        blocks.push_literal(data[n - 1], w);
    }
    blocks.flush(w, last);
    if !last {
        write_stored(w, &[], false);
    }
}

/// Buffers LZ77 symbols for one block and writes the block in its cheapest
/// form. A symbol is packed as `lit_or_len | dist << 16` (dist 0 = literal).
struct BlockWriter<'a> {
    data: &'a [u8],
    syms: Vec<u32>,
    lit_freq: [u32; 286],
    dist_freq: [u32; 30],
    /// Input range covered by the buffered symbols, for stored blocks.
    block_start: usize,
    block_len: usize,
}

impl<'a> BlockWriter<'a> {
    /// A writer for the symbols of `data[start..]`.
    fn new(data: &'a [u8], start: usize) -> Self {
        BlockWriter {
            data,
            syms: Vec::with_capacity(SYM_BUF),
            lit_freq: [0; 286],
            dist_freq: [0; 30],
            block_start: start,
            block_len: 0,
        }
    }

    #[inline]
    fn push_literal(&mut self, b: u8, w: &mut BitWriter) {
        self.syms.push(b as u32);
        self.lit_freq[b as usize] += 1;
        self.block_len += 1;
        if self.syms.len() >= SYM_BUF {
            self.flush(w, false);
        }
    }

    #[inline]
    fn push_match(&mut self, len: usize, dist: usize, w: &mut BitWriter) {
        self.syms.push(len as u32 | (dist as u32) << 16);
        self.lit_freq[257 + LEN_CODE[len] as usize] += 1;
        self.dist_freq[dist_code(dist)] += 1;
        self.block_len += len;
        if self.syms.len() >= SYM_BUF {
            self.flush(w, false);
        }
    }

    /// Bits needed for the buffered symbols (plus end-of-block) under the
    /// given code lengths, extra bits included.
    fn data_bits(&self, lit_lens: &[u8], dist_lens: &[u8]) -> u64 {
        let mut bits = 0u64;
        for (s, &f) in self.lit_freq.iter().enumerate() {
            if f != 0 {
                let extra = if s >= 257 { LEN_EXTRA[s - 257] as u64 } else { 0 };
                bits += f as u64 * (lit_lens[s] as u64 + extra);
            }
        }
        for (c, &f) in self.dist_freq.iter().enumerate() {
            if f != 0 {
                bits += f as u64 * (dist_lens[c] as u64 + DIST_EXTRA[c] as u64);
            }
        }
        bits
    }

    /// Writes the buffered symbols as one block (or several stored blocks).
    fn flush(&mut self, w: &mut BitWriter, last: bool) {
        self.lit_freq[256] = 1; // end-of-block
        let lit_lens = huffman_lengths(&self.lit_freq, 15);
        let dist_lens = huffman_lengths(&self.dist_freq, 15);
        let header = DynamicHeader::new(&lit_lens, &dist_lens);

        let dynamic_bits = 3 + header.bits + self.data_bits(&lit_lens, &dist_lens);
        let fixed_bits = 3 + self.data_bits(&FIXED_LIT_LENS, &FIXED_DIST_LENS);
        let stored_bits = stored_cost(self.block_len, w.bit_len());

        let raw = &self.data[self.block_start..self.block_start + self.block_len];
        if stored_bits < dynamic_bits.min(fixed_bits) {
            write_stored(w, raw, last);
        } else if fixed_bits <= dynamic_bits {
            w.put(last as u32, 1);
            w.put(1, 2);
            let lc = canonical_codes(&FIXED_LIT_LENS);
            let dc = canonical_codes(&FIXED_DIST_LENS);
            self.write_symbols(w, &lc, &FIXED_LIT_LENS, &dc, &FIXED_DIST_LENS);
        } else {
            w.put(last as u32, 1);
            w.put(2, 2);
            header.write(w);
            let lc = canonical_codes(&lit_lens);
            let dc = canonical_codes(&dist_lens);
            self.write_symbols(w, &lc, &lit_lens, &dc, &dist_lens);
        }

        self.syms.clear();
        self.lit_freq = [0; 286];
        self.dist_freq = [0; 30];
        self.block_start += self.block_len;
        self.block_len = 0;
    }

    fn write_symbols(&self, w: &mut BitWriter, lc: &[u16], ll: &[u8], dc: &[u16], dl: &[u8]) {
        for &s in &self.syms {
            let dist = (s >> 16) as usize;
            if dist == 0 {
                let b = s as usize;
                w.put(lc[b] as u32, ll[b] as u32);
            } else {
                let len = (s & 0xFFFF) as usize;
                let c = LEN_CODE[len] as usize;
                w.put(lc[257 + c] as u32, ll[257 + c] as u32);
                w.put((len - LEN_BASE[c] as usize) as u32, LEN_EXTRA[c] as u32);
                let d = dist_code(dist);
                w.put(dc[d] as u32, dl[d] as u32);
                w.put((dist - DIST_BASE[d] as usize) as u32, DIST_EXTRA[d] as u32);
            }
        }
        w.put(lc[256] as u32, ll[256] as u32);
    }
}

/// Bits for `len` bytes as stored blocks (at most 65535 bytes each), given
/// the current bit position (the first header is padded to a byte).
fn stored_cost(len: usize, bit_pos: u64) -> u64 {
    let blocks = len.div_ceil(65535).max(1) as u64;
    let first_pad = (8 - (bit_pos + 3) % 8) % 8;
    3 + first_pad + 32 + (blocks - 1) * 40 + 8 * len as u64
}

fn write_stored(w: &mut BitWriter, raw: &[u8], last: bool) {
    let mut chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }
    let count = chunks.len();
    for (i, ch) in chunks.into_iter().enumerate() {
        w.put((last && i + 1 == count) as u32, 1);
        w.put(0, 2);
        w.align();
        let len = ch.len() as u16;
        w.out.extend_from_slice(&len.to_le_bytes());
        w.out.extend_from_slice(&(!len).to_le_bytes());
        w.out.extend_from_slice(ch);
    }
}

/// The code-length part of a dynamic block header.
struct DynamicHeader {
    hlit: usize,
    hdist: usize,
    hclen: usize,
    /// Run-length coded lengths: (code-length symbol, extra-bits value).
    rle: Vec<(u8, u8)>,
    cl_lens: Vec<u8>,
    cl_codes: Vec<u16>,
    /// Header size in bits, excluding the 3-bit block header.
    bits: u64,
}

impl DynamicHeader {
    fn new(lit_lens: &[u8], dist_lens: &[u8]) -> Self {
        let hlit = lit_lens.iter().rposition(|&l| l != 0).map_or(0, |i| i + 1).max(257);
        let hdist = dist_lens.iter().rposition(|&l| l != 0).map_or(0, |i| i + 1).max(1);
        let mut all = Vec::with_capacity(hlit + hdist);
        all.extend_from_slice(&lit_lens[..hlit]);
        all.extend_from_slice(&dist_lens[..hdist]);
        // Repeat codes may run across the literal/distance boundary.
        let rle = rle_lengths(&all);
        let mut cl_freq = [0u32; 19];
        for &(sym, _) in &rle {
            cl_freq[sym as usize] += 1;
        }
        let cl_lens = huffman_lengths(&cl_freq, 7);
        let hclen = CL_ORDER.iter().rposition(|&s| cl_lens[s] != 0).map_or(0, |i| i + 1).max(4);
        let mut bits = 5 + 5 + 4 + 3 * hclen as u64;
        for &(sym, _) in &rle {
            bits += cl_lens[sym as usize] as u64 + cl_extra_bits(sym) as u64;
        }
        let cl_codes = canonical_codes(&cl_lens);
        DynamicHeader { hlit, hdist, hclen, rle, cl_lens, cl_codes, bits }
    }

    fn write(&self, w: &mut BitWriter) {
        w.put((self.hlit - 257) as u32, 5);
        w.put((self.hdist - 1) as u32, 5);
        w.put((self.hclen - 4) as u32, 4);
        for &s in &CL_ORDER[..self.hclen] {
            w.put(self.cl_lens[s] as u32, 3);
        }
        for &(sym, extra) in &self.rle {
            let s = sym as usize;
            w.put(self.cl_codes[s] as u32, self.cl_lens[s] as u32);
            w.put(extra as u32, cl_extra_bits(sym));
        }
    }
}

fn cl_extra_bits(sym: u8) -> u32 {
    match sym {
        16 => 2,
        17 => 3,
        18 => 7,
        _ => 0,
    }
}

/// Run-length codes a code-length sequence with symbols 16 (repeat previous
/// 3-6 times), 17 (3-10 zeros) and 18 (11-138 zeros).
fn rle_lengths(lens: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lens.len() {
        let v = lens[i];
        let mut run = 1;
        while i + run < lens.len() && lens[i + run] == v {
            run += 1;
        }
        i += run;
        if v == 0 {
            let mut r = run;
            while r >= 11 {
                let k = r.min(138);
                out.push((18, (k - 11) as u8));
                r -= k;
            }
            if r >= 3 {
                out.push((17, (r - 3) as u8));
                r = 0;
            }
            out.extend(std::iter::repeat_n((0, 0), r));
        } else {
            out.push((v, 0));
            let mut r = run - 1;
            while r >= 3 {
                let k = r.min(6);
                out.push((16, (k - 3) as u8));
                r -= k;
            }
            out.extend(std::iter::repeat_n((v, 0), r));
        }
    }
    out
}

/// Huffman code lengths for `freqs`, limited to `max_len` bits.
///
/// Builds an optimal tree with the two-queue method over symbols sorted by
/// (frequency, symbol), then, if it is too deep, folds the long codes into
/// `max_len` and restores the Kraft equality by lengthening the deepest short
/// codes (the miniz approach). At least two symbols always get a code, so the
/// result is a complete prefix code that every inflater accepts.
fn huffman_lengths(freqs: &[u32], max_len: usize) -> Vec<u8> {
    let mut lens = vec![0u8; freqs.len()];
    let mut syms: Vec<(u32, usize)> =
        freqs.iter().enumerate().filter(|&(_, &f)| f > 0).map(|(i, &f)| (f, i)).collect();
    // Pad to two symbols with zero-cost dummies so the code is complete.
    let mut filler = 0;
    while syms.len() < 2 && filler < freqs.len() {
        if freqs[filler] == 0 {
            syms.push((0, filler));
        }
        filler += 1;
    }
    syms.sort_unstable();
    let m = syms.len();
    if m < 2 {
        // Only possible when freqs has fewer than two entries.
        for &(_, s) in &syms {
            lens[s] = 1;
        }
        return lens;
    }

    // Two-queue Huffman: leaves 0..m are sorted, internal nodes m.. are
    // created in non-decreasing weight order, so the two smallest are always
    // at the front of one of the two queues.
    let total = 2 * m - 1;
    let mut weight = vec![0u64; total];
    let mut parent = vec![0usize; total];
    for (i, &(f, _)) in syms.iter().enumerate() {
        weight[i] = f as u64;
    }
    let (mut leaf, mut node) = (0usize, m);
    for next in m..total {
        let mut pick = || {
            if leaf < m && (node >= next || weight[leaf] <= weight[node]) {
                leaf += 1;
                leaf - 1
            } else {
                node += 1;
                node - 1
            }
        };
        let a = pick();
        let b = pick();
        weight[next] = weight[a] + weight[b];
        parent[a] = next;
        parent[b] = next;
    }
    let mut depth = vec![0usize; total];
    for i in (0..total - 1).rev() {
        depth[i] = depth[parent[i]] + 1;
    }

    // Count leaves per depth, folding everything deeper than max_len.
    let mut count = vec![0u32; max_len + 1];
    for &d in &depth[..m] {
        count[d.min(max_len)] += 1;
    }
    let full = 1u64 << max_len;
    let mut kraft: u64 = (1..=max_len).map(|l| (count[l] as u64) << (max_len - l)).sum();
    while kraft > full {
        // Drop one max-length code and split a shorter leaf into two longer
        // ones: the code count is unchanged and the Kraft sum falls by one.
        count[max_len] -= 1;
        for l in (1..max_len).rev() {
            if count[l] != 0 {
                count[l] -= 1;
                count[l + 1] += 2;
                break;
            }
        }
        kraft -= 1;
    }

    // Longest codes go to the least frequent symbols.
    let mut idx = 0;
    for l in (1..=max_len).rev() {
        for _ in 0..count[l] {
            lens[syms[idx].1] = l as u8;
            idx += 1;
        }
    }
    lens
}

/// Canonical Huffman codes for `lens`, bit-reversed for LSB-first output.
fn canonical_codes(lens: &[u8]) -> Vec<u16> {
    let mut bl_count = [0u32; 16];
    for &l in lens {
        bl_count[l as usize] += 1;
    }
    bl_count[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for bits in 1..16 {
        code = (code + bl_count[bits - 1]) << 1;
        next[bits] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                return 0;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            ((c as u16).reverse_bits()) >> (16 - l as u32)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Decompressor
// ---------------------------------------------------------------------------

/// Decompresses a zlib stream and verifies its Adler-32.
pub fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    zlib_decompress_limited(data, usize::MAX)
}

/// Like [`zlib_decompress`], but fails once the output would exceed `limit`
/// bytes, so a tiny hostile stream cannot allocate gigabytes.
pub fn zlib_decompress_limited(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 2 {
        return Err("zlib: stream too short".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if cmf & 0x0F != 8 {
        return Err("zlib: unsupported compression method".into());
    }
    if cmf >> 4 > 7 {
        return Err("zlib: invalid window size".into());
    }
    if (((cmf as u16) << 8) | flg as u16) % 31 != 0 {
        return Err("zlib: bad header check".into());
    }
    if flg & 0x20 != 0 {
        return Err("zlib: preset dictionary not supported".into());
    }
    let mut out = Vec::with_capacity(limit.min(data.len().saturating_mul(4)).min(1 << 26));
    let used = inflate(&data[2..], &mut out, limit)?;
    let tail = &data[2 + used..];
    if tail.len() < 4 {
        return Err("zlib: missing Adler-32".into());
    }
    let want = u32::from_be_bytes([tail[0], tail[1], tail[2], tail[3]]);
    if adler32(&out) != want {
        return Err("zlib: Adler-32 mismatch".into());
    }
    Ok(out)
}

const EOF_MSG: &str = "deflate: unexpected end of data";

/// LSB-first bit reader. Bits above `cnt` in `buf` may hold copies of bytes
/// not yet consumed; they always equal what a later refill puts there.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    cnt: u32,
}

impl<'a> BitReader<'a> {
    #[inline]
    fn refill(&mut self) {
        if self.pos + 8 <= self.data.len() {
            self.buf |= load64(self.data, self.pos) << self.cnt;
            let take = (63 - self.cnt) / 8;
            self.pos += take as usize;
            self.cnt += take * 8;
        } else {
            while self.cnt <= 56 && self.pos < self.data.len() {
                self.buf |= (self.data[self.pos] as u64) << self.cnt;
                self.pos += 1;
                self.cnt += 8;
            }
        }
    }

    #[inline]
    fn bits(&mut self, n: u32) -> Result<u32, String> {
        if self.cnt < n {
            self.refill();
            if self.cnt < n {
                return Err(EOF_MSG.into());
            }
        }
        let v = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.cnt -= n;
        Ok(v)
    }

    /// Drops bits to the next byte boundary and hands whole buffered bytes
    /// back to the input, so the caller can read bytes directly at `pos`.
    fn align_to_byte(&mut self) {
        self.cnt -= self.cnt % 8;
        self.pos -= (self.cnt / 8) as usize;
        self.buf = 0;
        self.cnt = 0;
    }
}

const FAST_BITS: u32 = 10;

/// Huffman decoding table: a direct lookup for codes up to FAST_BITS long
/// (entry = symbol | length << 9, 0 = miss) and a canonical bit-by-bit walk
/// for longer codes.
struct Huffman {
    fast: Vec<u16>,
    count: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lens: &[u8]) -> Result<Self, String> {
        let mut count = [0u16; 16];
        for &l in lens {
            if l > 15 {
                return Err("deflate: bad code length".into());
            }
            count[l as usize] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err("deflate: over-subscribed Huffman code".into());
            }
        }
        // Incomplete codes are allowed; unused bit patterns fail at decode.
        let mut offs = [0usize; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + count[l] as usize;
        }
        let used = offs[15] + count[15] as usize;
        let mut symbols = vec![0u16; used];
        for (s, &l) in lens.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize]] = s as u16;
                offs[l as usize] += 1;
            }
        }
        let mut fast = vec![0u16; 1 << FAST_BITS];
        let (mut code, mut idx) = (0u32, 0usize);
        for len in 1..=FAST_BITS {
            for _ in 0..count[len as usize] {
                let entry = symbols[idx] | (len as u16) << 9;
                let mut i = ((code as u16).reverse_bits() >> (16 - len)) as usize;
                while i < fast.len() {
                    fast[i] = entry;
                    i += 1 << len;
                }
                idx += 1;
                code += 1;
            }
            code <<= 1;
        }
        Ok(Huffman { fast, count, symbols })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader) -> Result<u16, String> {
        if br.cnt < 15 {
            br.refill();
        }
        let e = self.fast[(br.buf & ((1 << FAST_BITS) - 1)) as usize];
        if e != 0 {
            let len = (e >> 9) as u32;
            if len > br.cnt {
                return Err(EOF_MSG.into());
            }
            br.buf >>= len;
            br.cnt -= len;
            return Ok(e & 0x1FF);
        }
        // Slow path (as in zlib's puff): extend the code one bit at a time.
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= br.bits(1)? as i32;
            let count = self.count[len] as i32;
            if code - first < count {
                return Ok(self.symbols[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("deflate: invalid Huffman code".into())
    }
}

/// Inflates raw DEFLATE data into `out`; returns the number of input bytes
/// consumed (up to the byte boundary after the final block).
fn inflate(data: &[u8], out: &mut Vec<u8>, limit: usize) -> Result<usize, String> {
    let mut br = BitReader { data, pos: 0, buf: 0, cnt: 0 };
    let mut fixed: Option<(Huffman, Huffman)> = None;
    loop {
        let last = br.bits(1)? == 1;
        match br.bits(2)? {
            0 => {
                br.align_to_byte();
                let p = br.pos;
                let hdr = data.get(p..p + 4).ok_or(EOF_MSG)?;
                let len = u16::from_le_bytes([hdr[0], hdr[1]]);
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]);
                if len != !nlen {
                    return Err("deflate: stored block length check failed".into());
                }
                let body = data.get(p + 4..p + 4 + len as usize).ok_or(EOF_MSG)?;
                if body.len() > limit - out.len() {
                    return Err("deflate: output exceeds limit".into());
                }
                out.extend_from_slice(body);
                br.pos = p + 4 + len as usize;
            }
            1 => {
                if fixed.is_none() {
                    fixed = Some((Huffman::new(&FIXED_LIT_LENS)?, Huffman::new(&FIXED_DIST_LENS)?));
                }
                if let Some((lit, dist)) = &fixed {
                    inflate_codes(&mut br, out, lit, dist, limit)?;
                }
            }
            2 => {
                let (lit, dist) = read_dynamic_tables(&mut br)?;
                inflate_codes(&mut br, out, &lit, &dist, limit)?;
            }
            _ => return Err("deflate: invalid block type".into()),
        }
        if last {
            break;
        }
    }
    Ok(br.pos - (br.cnt / 8) as usize)
}

fn read_dynamic_tables(br: &mut BitReader) -> Result<(Huffman, Huffman), String> {
    let hlit = br.bits(5)? as usize + 257;
    let hdist = br.bits(5)? as usize + 1;
    let hclen = br.bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("deflate: too many length or distance codes".into());
    }
    let mut cl_lens = [0u8; 19];
    for &s in &CL_ORDER[..hclen] {
        cl_lens[s] = br.bits(3)? as u8;
    }
    let cl = Huffman::new(&cl_lens)?;
    let mut lens = vec![0u8; hlit + hdist];
    let mut i = 0;
    while i < lens.len() {
        let sym = cl.decode(br)?;
        let (value, repeat) = match sym {
            0..=15 => (sym as u8, 1),
            16 => {
                if i == 0 {
                    return Err("deflate: repeat with no previous length".into());
                }
                (lens[i - 1], 3 + br.bits(2)? as usize)
            }
            17 => (0, 3 + br.bits(3)? as usize),
            18 => (0, 11 + br.bits(7)? as usize),
            _ => return Err("deflate: bad code-length symbol".into()),
        };
        if i + repeat > lens.len() {
            return Err("deflate: code lengths overflow".into());
        }
        lens[i..i + repeat].fill(value);
        i += repeat;
    }
    if lens[256] == 0 {
        return Err("deflate: missing end-of-block code".into());
    }
    Ok((Huffman::new(&lens[..hlit])?, Huffman::new(&lens[hlit..])?))
}

fn inflate_codes(
    br: &mut BitReader,
    out: &mut Vec<u8>,
    lit: &Huffman,
    dist: &Huffman,
    limit: usize,
) -> Result<(), String> {
    loop {
        let sym = lit.decode(br)? as usize;
        if sym < 256 {
            if out.len() >= limit {
                return Err("deflate: output exceeds limit".into());
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let i = sym - 257;
            if i >= 29 {
                return Err("deflate: invalid length code".into());
            }
            let len = LEN_BASE[i] as usize + br.bits(LEN_EXTRA[i] as u32)? as usize;
            let ds = dist.decode(br)? as usize;
            if ds >= 30 {
                return Err("deflate: invalid distance code".into());
            }
            let d = DIST_BASE[ds] as usize + br.bits(DIST_EXTRA[ds] as u32)? as usize;
            if d > out.len() {
                return Err("deflate: distance too far back".into());
            }
            if len > limit - out.len() {
                return Err("deflate: output exceeds limit".into());
            }
            let start = out.len() - d;
            if d >= len {
                out.extend_from_within(start..start + len);
            } else {
                // Overlapping copy: the source is periodic with period d, so
                // doubling copies from `start` reproduce it.
                let mut left = len;
                while left > 0 {
                    let n = left.min(out.len() - start);
                    out.extend_from_within(start..start + n);
                    left -= n;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The single-stream compressor, whatever the input size.
    fn single(data: &[u8]) -> Vec<u8> {
        let mut w = BitWriter::with_capacity(data.len() / 3 + 64);
        w.out.extend_from_slice(&[0x78, 0x9C]);
        deflate(data, 0, &mut w, true);
        w.align();
        w.out.extend_from_slice(&adler32(data).to_be_bytes());
        w.out
    }

    fn random(n: usize, seed: u64) -> Vec<u8> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = crate::noise::mix64(s);
                s as u8
            })
            .collect()
    }

    /// Inputs of several kinds: noise, a short alphabet, a 20 KiB random block
    /// repeated (its matches cross every chunk boundary), runs and text.
    fn samples(n: usize) -> Vec<Vec<u8>> {
        let block = random(20_000, 3);
        let text = b"the quick brown fox jumps over the lazy dog; ".repeat(n / 45 + 1);
        vec![
            random(n, 1),
            random(n, 2).iter().map(|b| b % 7).collect(),
            block.iter().copied().cycle().take(n).collect(),
            (0..n).map(|i| (i / 300) as u8).collect(),
            text[..n].to_vec(),
        ]
    }

    #[test]
    fn chunked_streams_round_trip() {
        for n in [PAR_MIN, PAR_MIN + 1, 5 * PAR_CHUNK + 1, 5 * PAR_CHUNK + 2, 5 * PAR_CHUNK + 3, 6 * PAR_CHUNK, 900_001] {
            for (k, data) in samples(n).iter().enumerate() {
                let z = zlib_compress(data);
                assert_eq!(&z[..2], &[0x78, 0x9C]);
                let back = zlib_decompress(&z).unwrap_or_else(|e| panic!("n={n} kind={k}: {e}"));
                assert!(back == *data, "n={n} kind={k}: round trip differs");
            }
        }
    }

    #[test]
    fn chunked_output_does_not_depend_on_threads() {
        for data in samples(PAR_MIN + 3 * PAR_CHUNK + 777) {
            let one = zlib_compress_chunked(&data, 1);
            for t in [2, 3, 8, 64] {
                assert!(zlib_compress_chunked(&data, t) == one, "{t} threads gave different bytes");
            }
            assert!(zlib_compress(&data) == one);
        }
    }

    #[test]
    fn chunks_see_the_previous_32k() {
        // Without the preset dictionary every chunk would spell out the 20 KiB
        // block again; with it the chunked stream is as small as one stream.
        for data in samples(8 * PAR_CHUNK) {
            let (chunked, one) = (zlib_compress(&data).len(), single(&data).len());
            assert!(chunked as f64 <= one as f64 * 1.01 + 8.0 * 64.0, "chunked {chunked} bytes vs one stream {one}");
        }
    }

    #[test]
    fn small_inputs_stay_one_stream() {
        for n in [0, 1, 2, 3, 100, 40_000, PAR_MIN - 1] {
            for data in samples(n) {
                assert!(zlib_compress(&data) == single(&data), "n={n}");
            }
        }
    }

    #[test]
    fn inner_chunks_end_with_a_sync_flush() {
        let data = random(PAR_CHUNK, 9);
        let mut w = BitWriter::with_capacity(0);
        deflate(&data, 0, &mut w, false);
        assert_eq!(w.nbits, 0, "must stop on a byte boundary");
        assert_eq!(&w.out[w.out.len() - 4..], &[0, 0, 0xFF, 0xFF]);
    }
}
