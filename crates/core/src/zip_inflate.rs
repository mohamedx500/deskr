//! Bounded, `#![forbid(unsafe_code)]` RFC 1951 raw DEFLATE decompressor for verified cursor ZIPs.

use crate::config_reload::val_err;
use crate::error::CoreError;

const MAX_BITS: usize = 15;
const CODE_LEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LEN_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
}

impl<'a> BitReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            bits: 0,
        }
    }

    fn read_bits(&mut self, count: u8) -> Result<u32, CoreError> {
        while self.bits < count {
            if self.pos >= self.data.len() {
                return Err(val_err("zip.inflate", "unexpected EOF in deflate stream"));
            }
            self.buf |= u32::from(self.data[self.pos]) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
        let mask = if count == 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        let val = self.buf & mask;
        self.buf >>= count;
        self.bits -= count;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop = self.bits & 7;
        self.buf >>= drop;
        self.bits -= drop;
    }

    fn read_aligned_u16(&mut self) -> Result<u16, CoreError> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

struct HuffTable {
    counts: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, CoreError> {
        let mut counts = [0u16; MAX_BITS + 1];
        for &len in lengths {
            if usize::from(len) > MAX_BITS {
                return Err(val_err("zip.inflate", "huffman code length > 15"));
            }
            counts[usize::from(len)] += 1;
        }
        counts[0] = 0;
        let mut offs = [0usize; MAX_BITS + 1];
        let mut total = 0usize;
        for b in 1..=MAX_BITS {
            offs[b] = total;
            total += usize::from(counts[b]);
        }
        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len != 0 {
                let idx = &mut offs[usize::from(len)];
                symbols[*idx] = sym as u16;
                *idx += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, CoreError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..=MAX_BITS {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let slot = index + (code - first) as usize;
                return self
                    .symbols
                    .get(slot)
                    .copied()
                    .ok_or_else(|| val_err("zip.inflate", "invalid huffman symbol index"));
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(val_err("zip.inflate", "invalid huffman code"))
    }
}

/// Decompresses a raw RFC 1951 DEFLATE stream, strictly enforcing `max_output_bytes`.
pub fn inflate_raw_bounded(src: &[u8], max_output_bytes: usize) -> Result<Vec<u8>, CoreError> {
    let mut br = BitReader::new(src);
    let mut out = Vec::with_capacity(src.len().min(max_output_bytes));
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => decode_stored_block(&mut br, &mut out, max_output_bytes)?,
            1 => {
                let (lit, dist) = fixed_tables()?;
                decode_huffman_block(&mut br, &lit, &dist, &mut out, max_output_bytes)?;
            }
            2 => {
                let (lit, dist) = read_dynamic_tables(&mut br)?;
                decode_huffman_block(&mut br, &lit, &dist, &mut out, max_output_bytes)?;
            }
            _ => return Err(val_err("zip.inflate", "reserved deflate block type 3")),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

fn decode_stored_block(
    br: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), CoreError> {
    br.align_byte();
    let len = br.read_aligned_u16()?;
    let nlen = br.read_aligned_u16()?;
    if len != !nlen {
        return Err(val_err("zip.inflate", "corrupt stored block length check"));
    }
    let count = usize::from(len);
    if out.len().saturating_add(count) > max_out {
        return Err(val_err(
            "zip.inflate",
            "decompressed block exceeds size cap",
        ));
    }
    for _ in 0..count {
        out.push(br.read_bits(8)? as u8);
    }
    Ok(())
}

fn fixed_tables() -> Result<(HuffTable, HuffTable), CoreError> {
    let mut lit = [0u8; 288];
    lit[0..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..288].fill(8);
    let dist = [5u8; 32];
    Ok((
        HuffTable::from_lengths(&lit)?,
        HuffTable::from_lengths(&dist)?,
    ))
}

fn read_dynamic_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable), CoreError> {
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(val_err(
            "zip.inflate",
            "dynamic huffman header out of range",
        ));
    }
    let mut cl_lens = [0u8; 19];
    for &idx in &CODE_LEN_ORDER[..hclen] {
        cl_lens[idx] = br.read_bits(3)? as u8;
    }
    let cl_table = HuffTable::from_lengths(&cl_lens)?;
    let mut lens = Vec::with_capacity(hlit + hdist);
    while lens.len() < hlit + hdist {
        let sym = cl_table.decode(br)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens.last().ok_or_else(|| {
                    val_err("zip.inflate", "repeat code 16 with no previous length")
                })?;
                let rep = br.read_bits(2)? as usize + 3;
                lens.resize((lens.len() + rep).min(hlit + hdist), prev);
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                lens.resize((lens.len() + rep).min(hlit + hdist), 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                lens.resize((lens.len() + rep).min(hlit + hdist), 0);
            }
            _ => return Err(val_err("zip.inflate", "invalid code-length symbol")),
        }
    }
    Ok((
        HuffTable::from_lengths(&lens[..hlit])?,
        HuffTable::from_lengths(&lens[hlit..hlit + hdist])?,
    ))
}

fn decode_huffman_block(
    br: &mut BitReader<'_>,
    lit_table: &HuffTable,
    dist_table: &HuffTable,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), CoreError> {
    loop {
        let sym = usize::from(lit_table.decode(br)?);
        if sym < 256 {
            if out.len() >= max_out {
                return Err(val_err("zip.inflate", "decompressed output exceeds cap"));
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else if sym <= 285 {
            let lidx = sym - 257;
            let length = LEN_BASE[lidx] + br.read_bits(LEN_EXTRA[lidx])? as usize;
            let dsym = usize::from(dist_table.decode(br)?);
            if dsym >= DIST_BASE.len() {
                return Err(val_err("zip.inflate", "invalid distance symbol"));
            }
            let dist = DIST_BASE[dsym] + br.read_bits(DIST_EXTRA[dsym])? as usize;
            if dist == 0 || dist > out.len() {
                return Err(val_err("zip.inflate", "LZ77 back-reference out of bounds"));
            }
            if out.len().saturating_add(length) > max_out {
                return Err(val_err("zip.inflate", "decompressed LZ77 exceeds cap"));
            }
            for _ in 0..length {
                let byte = out[out.len() - dist];
                out.push(byte);
            }
        } else {
            return Err(val_err("zip.inflate", "invalid literal/length symbol"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflate_handles_stored_fixed_and_rejects_oversized_cap() {
        // Raw DEFLATE stored block for b"deskr!" (BFINAL=1, BTYPE=00 -> 0x01, LEN=6, NLEN=!6)
        let stored = [
            0x01, 0x06, 0x00, 0xF9, 0xFF, b'd', b'e', b's', b'k', b'r', b'!',
        ];
        assert_eq!(inflate_raw_bounded(&stored, 32).expect("stored"), b"deskr!");
        assert!(inflate_raw_bounded(&stored, 4).is_err());

        // Raw DEFLATE fixed-Huffman encoding of "hello hello hello" (6 literals + back-ref len=11,dist=6).
        let fixed_hello = [0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x57, 0xC8, 0x40, 0x90, 0x00];
        assert_eq!(
            inflate_raw_bounded(&fixed_hello, 64).expect("fixed"),
            b"hello hello hello"
        );
    }
}
