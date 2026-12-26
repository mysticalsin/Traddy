//! Storage form of a dataset: a header, JSON for the descriptions, small variable-length differences for the
//! bars (about ten bytes each), and a SHA-256 of everything before it, checked first when reading.
use crate::Dataset;
use traddy_domain::*;

const MAGIC: &[u8; 4] = b"TRDB";
const VERSION: u8 = 1;
/// Length of the hex digest at the end.
const DIGEST: usize = 64;

pub fn encode(d: &Dataset) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.bars.len() * 12 + 4096);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    // These types hold only strings, numbers and lists, which always serialise.
    for part in [serde_json::to_vec(&d.meta), serde_json::to_vec(&d.quality), serde_json::to_vec(&d.truth)] {
        let json = part.unwrap_or_default();
        put(&mut out, json.len() as i64);
        out.extend_from_slice(&json);
    }
    put(&mut out, d.bars.len() as i64);
    let (mut t, mut step, mut close) = (0i64, 0i64, 0i64);
    for b in &d.bars {
        // Neighbouring bars are alike, so differences are short: most times cost one byte.
        let dt = b.t.wrapping_sub(t);
        put(&mut out, dt.wrapping_sub(step));
        for x in [b.o.wrapping_sub(close), b.h.wrapping_sub(b.o), b.o.wrapping_sub(b.l), b.c.wrapping_sub(b.o), b.v, b.s as i64] {
            put(&mut out, x);
        }
        (t, step, close) = (b.t, dt, b.c);
    }
    let digest = sha256(&out);
    out.extend_from_slice(digest.as_bytes());
    out
}

pub fn decode(bytes: &[u8]) -> ApiResult<Dataset> {
    let broken = |why: &str| {
        ApiError::new("corrupt", format!("The stored dataset cannot be read: {why}."))
            .hint("Import or generate it again, or restore a backup.")
    };
    if bytes.len() < MAGIC.len() + 1 + DIGEST || &bytes[..4] != MAGIC {
        return Err(broken("it is not a Traddy dataset"));
    }
    if bytes[4] != VERSION {
        return Err(broken("it was written by another version of Traddy"));
    }
    let (body, digest) = bytes.split_at(bytes.len() - DIGEST);
    if sha256(body).as_bytes() != digest {
        return Err(broken("its checksum does not match"));
    }
    // From here on the bytes are as written, but a file made by hand may still hold nonsense.
    read(&mut &body[5..]).ok_or_else(|| broken("its contents are inconsistent"))
}

fn read(r: &mut &[u8]) -> Option<Dataset> {
    let meta: DatasetMeta = json(r)?;
    let quality = json(r)?;
    let truth = json(r)?;
    let n = usize::try_from(take(r)?).ok()?;
    // A bar needs at least seven bytes, which bounds the memory a false count can claim.
    if n > r.len() / 7 || n != meta.bars as usize {
        return None;
    }
    let mut bars: Vec<Bar> = Vec::with_capacity(n);
    let (mut t, mut step, mut close) = (0i64, 0i64, 0i64);
    for _ in 0..n {
        step = step.wrapping_add(take(r)?);
        let next = t.wrapping_add(step);
        let o = close.wrapping_add(take(r)?);
        let h = o.wrapping_add(take(r)?);
        let l = o.wrapping_sub(take(r)?);
        let c = o.wrapping_add(take(r)?);
        let b = Bar { t: next, o, h, l, c, v: take(r)?, s: i32::try_from(take(r)?).ok()? };
        if !b.is_valid() || bars.last().is_some_and(|p| p.t >= b.t) {
            return None;
        }
        (t, close) = (b.t, b.c);
        bars.push(b);
    }
    r.is_empty().then_some(Dataset { meta, quality, bars, truth })
}

fn json<T: serde::de::DeserializeOwned>(r: &mut &[u8]) -> Option<T> {
    let n = usize::try_from(take(r)?).ok()?;
    let (head, rest) = r.split_at_checked(n)?;
    *r = rest;
    serde_json::from_slice(head).ok()
}

/// Seven bits per byte, small numbers of either sign first.
fn put(out: &mut Vec<u8>, x: i64) {
    let mut z = ((x << 1) ^ (x >> 63)) as u64;
    while z >= 0x80 {
        out.push(z as u8 | 0x80);
        z >>= 7;
    }
    out.push(z as u8);
}

fn take(r: &mut &[u8]) -> Option<i64> {
    let mut z = 0u64;
    for shift in (0..70).step_by(7) {
        let (&b, rest) = r.split_first()?;
        *r = rest;
        z |= ((b & 0x7F) as u64).checked_shl(shift)?;
        if b < 0x80 {
            return Some((z >> 1) as i64 ^ -((z & 1) as i64));
        }
    }
    None
}
