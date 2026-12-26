//! A small text vector that needs no model: character n-grams hashed into a fixed number of buckets. It finds
//! misspellings and related word forms that exact words miss. It does not understand meaning.

pub const DIMS: usize = 256;
pub type Vector = [f32; DIMS];

/// Unit-length vector of the hashed 3, 4 and 5 character grams, or all zeros for text without letters.
pub fn embed(text: &str) -> Vector {
    let mut v = [0f32; DIMS];
    for w in crate::text::terms(text) {
        // The spaces mark where a word starts and ends.
        let chars: Vec<char> = format!(" {w} ").chars().collect();
        for n in 3..=5 {
            for gram in chars.windows(n) {
                let mut h = 0xcbf2_9ce4_8422_2325u64;
                for c in gram {
                    h = (h ^ *c as u64).wrapping_mul(0x0100_0000_01b3);
                }
                h ^= h >> 32;
                // A sign bit makes collisions cancel on average instead of adding up.
                v[(h % DIMS as u64) as usize] += if h & (1 << 20) == 0 { 1.0 } else { -1.0 };
            }
        }
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        v.iter_mut().for_each(|x| *x /= norm);
    }
    v
}

pub fn cosine(a: &Vector, b: &Vector) -> f64 {
    // Eight running sums let the compiler use vector instructions.
    let mut s = [0f32; 8];
    for (x, y) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for i in 0..8 {
            s[i] += x[i] * y[i];
        }
    }
    s.iter().sum::<f32>() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn related_spellings_are_closer_than_other_words() {
        let q = embed("continuation after correction");
        let near = cosine(&q, &embed("corrections and continuations"));
        let far = cosine(&q, &embed("payroll figures beat estimates"));
        assert!(near > 0.5 && near > far + 0.3, "{near} {far}");
        assert!((cosine(&q, &q) - 1.0).abs() < 1e-5);
        assert_eq!(cosine(&embed(""), &q), 0.0);
    }
}
