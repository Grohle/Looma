//! The random numbers of a render: Owen-scrambled Sobol points, taken two dimensions at a time.
//!
//! Every pair of dimensions is the first two of Sobol's sequence with its points in an order and
//! a scramble of its own, after B. Burley, "Practical Hash-based Owen Scrambling", JCGT 9(4),
//! 2020. A number depends only on the pixel, the sample and the pair: not on the order the picture
//! is drawn in, nor on how many helpers draw it.

/// The pairs of one sample of one pixel, handed out in the order they are asked for.
pub struct Sampler {
    seed: u32,
    index: u32,
    pair: u32,
}

pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// A permutation of the bits of `x` in which each depends only on the ones above it.
fn owen(x: u32, seed: u32) -> u32 {
    let mut x = x.reverse_bits();
    x ^= x.wrapping_mul(0x3d20_adea);
    x = x.wrapping_add(seed);
    x = x.wrapping_mul((seed >> 16) | 1);
    x ^= x.wrapping_mul(0x0552_6c56);
    x ^= x.wrapping_mul(0x53a2_2864);
    x.reverse_bits()
}

fn unit(x: u32) -> f32 {
    // 24 bits: always under 1.
    (x >> 8) as f32 * (1.0 / 16_777_216.0)
}

impl Sampler {
    pub fn new(x: u32, y: u32, index: u32) -> Sampler {
        Sampler { seed: hash(x ^ hash(y.wrapping_add(0x9e37_79b9))), index, pair: 0 }
    }

    pub fn two(&mut self) -> (f32, f32) {
        self.pair += 1;
        let seed = hash(self.seed ^ self.pair.wrapping_mul(0x9e37_79b9));
        let index = owen(self.index, seed);
        // The second dimension's matrix is Pascal's triangle: each column is the one before it
        // xor itself moved by one.
        let (mut y, mut column, mut rest) = (0u32, 1u32 << 31, index);
        while rest != 0 {
            if rest & 1 != 0 {
                y ^= column;
            }
            rest >>= 1;
            column ^= column >> 1;
        }
        (unit(owen(index.reverse_bits(), hash(seed ^ 1))), unit(owen(y, hash(seed ^ 2))))
    }

    pub fn one(&mut self) -> f32 {
        self.two().0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_of_a_pixel_are_spread_out() {
        // Sixteen points of any pair leave none of the 4 by 4 cells empty, and no strip of any pair twice.
        for (x, y) in [(0, 0), (17, 250), (1199, 3)] {
            for pair in 0..6 {
                let mut cells = [0; 16];
                let mut strips = [0; 16];
                for i in 0..16 {
                    let mut s = Sampler::new(x, y, i);
                    (0..pair).for_each(|_| {
                        s.two();
                    });
                    let (u, v) = s.two();
                    assert!((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v));
                    cells[(u * 4.0) as usize * 4 + (v * 4.0) as usize] += 1;
                    strips[(u * 16.0) as usize] += 1;
                }
                assert_eq!((cells, strips), ([1; 16], [1; 16]), "pixel {x},{y} pair {pair}");
            }
        }
    }

    #[test]
    fn pixels_do_not_share_their_numbers() {
        let mut a = Sampler::new(4, 5, 0);
        let mut b = Sampler::new(5, 4, 0);
        assert_ne!(a.two(), b.two());
    }
}
