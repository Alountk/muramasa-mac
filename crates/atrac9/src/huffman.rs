//! Huffman decoding by table lookup. Ported from LibAtrac9's `huffCodes.c` (MIT, Copyright (c) 2018 Alex Barney).
use crate::bits::{sign_extend, Bits};
use crate::huffman_tables::{SCALE_FACTORS_SIGNED, SCALE_FACTORS_UNSIGNED, SPECTRUM};
use std::sync::OnceLock;

/// A codebook as the tables give it.
#[derive(Clone, Copy)]
pub(crate) struct Book {
    pub bits: &'static [u8],
    pub codes: &'static [u16],
    pub value_count: u8,
    pub value_count_power: u8,
    pub value_bits: u8,
    pub value_max: u16,
    pub max_bit_size: u8,
}

/// A codebook with its lookup table: entry `c` is the value whose code starts the `max_bit_size` bits `c`.
pub(crate) struct Codebook {
    pub book: Book,
    lookup: Vec<u8>,
}

impl Codebook {
    fn new(book: Book) -> Codebook {
        let mut lookup = vec![0u8; 1 << book.max_bit_size];
        for (i, (&bits, &code)) in book.bits.iter().zip(book.codes).enumerate() {
            if bits == 0 {
                continue;
            }
            let unused = book.max_bit_size - bits;
            let start = usize::from(code) << unused;
            lookup[start..start + (1 << unused)].fill(i as u8);
        }
        Codebook { book, lookup }
    }

    pub(crate) fn read(&self, br: &mut Bits, signed: bool) -> i32 {
        let code = br.peek(u32::from(self.book.max_bit_size)) as usize;
        let value = self.lookup[code];
        br.skip(usize::from(self.book.bits[usize::from(value)]));
        if signed {
            sign_extend(i32::from(value), u32::from(self.book.value_bits))
        } else {
            i32::from(value)
        }
    }

    /// Spreads the grouped `values` of a quantisation unit over `spectrum[index..index + band_count]`.
    pub(crate) fn spread(
        &self,
        spectrum: &mut [i32],
        mut index: usize,
        band_count: usize,
        values: &[i32],
    ) {
        let b = &self.book;
        let count = band_count >> b.value_count_power;
        let mask = (1 << b.value_bits) - 1;
        for &v in &values[..count] {
            let mut value = v;
            for _ in 0..b.value_count {
                spectrum[index] = sign_extend(value & mask, u32::from(b.value_bits));
                index += 1;
                value >>= b.value_bits;
            }
        }
    }
}

pub(crate) struct Codebooks {
    pub scale_factors_unsigned: Vec<Option<Codebook>>,
    pub scale_factors_signed: Vec<Option<Codebook>>,
    /// `[set][precision][codebook index]`.
    pub spectrum: Vec<Vec<Vec<Option<Codebook>>>>,
}

pub(crate) fn codebooks() -> &'static Codebooks {
    static BOOKS: OnceLock<Codebooks> = OnceLock::new();
    BOOKS.get_or_init(|| {
        let build = |b: &Option<Book>| b.map(Codebook::new);
        Codebooks {
            scale_factors_unsigned: SCALE_FACTORS_UNSIGNED.iter().map(build).collect(),
            scale_factors_signed: SCALE_FACTORS_SIGNED.iter().map(build).collect(),
            spectrum: SPECTRUM
                .iter()
                .map(|set| set.iter().map(|p| p.iter().map(build).collect()).collect())
                .collect(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_of_every_book_reads_back_as_its_value() {
        let all = codebooks();
        let books = all
            .scale_factors_unsigned
            .iter()
            .chain(&all.scale_factors_signed)
            .chain(all.spectrum.iter().flatten().flatten())
            .flatten();
        let mut checked = 0;
        for cb in books {
            for (i, (&bits, &code)) in cb.book.bits.iter().zip(cb.book.codes).enumerate() {
                if bits == 0 {
                    continue;
                }
                // The code, then ones: what follows must not change the value.
                let word =
                    (u32::from(code) << (32 - u32::from(bits))) | ((1u32 << (32 - bits)) - 1);
                let data = word.to_be_bytes();
                let mut br = Bits::new(&data);
                assert_eq!(cb.read(&mut br, false), i as i32);
                assert_eq!(br.position, usize::from(bits));
                checked += 1;
            }
        }
        assert!(checked > 2000, "{checked}");
    }
}
