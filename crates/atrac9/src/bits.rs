//! Reading a frame MSB-first. Ported from LibAtrac9's `bit_reader.c` (MIT, Copyright (c) 2018 Alex Barney).
//!
//! Reading past the end of the data reads zeros: the C reader reads whatever follows the frame in memory, which
//! never changes a value it decodes (a Huffman peek past the end only looks at bits it does not consume).

pub(crate) struct Bits<'a> {
    data: &'a [u8],
    pub(crate) position: usize,
}

impl<'a> Bits<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Bits<'a> {
        Bits { data, position: 0 }
    }

    /// The next `bits` (0 to 32) bits as an unsigned value, without moving.
    pub(crate) fn peek(&self, bits: u32) -> i32 {
        if bits == 0 {
            return 0;
        }
        let byte = self.position / 8;
        let mut word = 0u64;
        for k in 0..5 {
            word = word << 8 | u64::from(self.data.get(byte + k).copied().unwrap_or(0));
        }
        let shift = 40 - (self.position % 8) as u32 - bits;
        ((word >> shift) & ((1u64 << bits) - 1)) as i32
    }

    pub(crate) fn read(&mut self, bits: u32) -> i32 {
        let value = self.peek(bits);
        self.position += bits as usize;
        value
    }

    /// Two's complement of `bits` bits.
    pub(crate) fn read_signed(&mut self, bits: u32) -> i32 {
        sign_extend(self.read(bits), bits)
    }

    /// `bits` bits less `2^(bits - 1)`.
    pub(crate) fn read_offset_binary(&mut self, bits: u32) -> i32 {
        self.read(bits) - (1 << (bits - 1))
    }

    pub(crate) fn skip(&mut self, bits: usize) {
        self.position += bits;
    }

    pub(crate) fn align(&mut self, multiple: usize) {
        let rest = self.position % multiple;
        if rest != 0 {
            self.position += multiple - rest;
        }
    }
}

pub(crate) fn sign_extend(value: i32, bits: u32) -> i32 {
    let shift = 32 - bits;
    (value << shift) >> shift
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_msb_first_across_bytes() {
        let mut b = Bits::new(&[0b1010_1100, 0b0110_1011, 0xff]);
        assert_eq!(b.read(3), 0b101);
        assert_eq!(b.read(7), 0b011_0001);
        assert_eq!(b.read_signed(4), -6); // 0b1010
        assert_eq!(b.read_offset_binary(2), 1); // 0b11 - 2
        b.align(8);
        assert_eq!(b.position, 16);
        assert_eq!(b.read(8), 0xff);
        // Past the end: zeros.
        assert_eq!(b.read(25), 0);
    }

    #[test]
    fn thirty_two_bits_at_an_odd_position() {
        let mut b = Bits::new(&[0x7f, 0xff, 0xff, 0xff, 0xff]);
        b.skip(1);
        assert_eq!(b.peek(32), -1);
    }
}
