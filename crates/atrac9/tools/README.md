# ATRAC9 tools

Scripts that produce what the crate is checked against. None of them runs in the build.

- `gen_huff.py huffCodes.c out.rs`, then `rustfmt --edition 2021 out.rs`: writes `src/huffman_tables.rs` from
  LibAtrac9's `C/src/huffCodes.c` (commit `efca2e3`, MIT). The result matches the committed file byte for byte.
- `extract.py NinPri.cpk dir count`: copies ATRAC9 RIFF files (WAVEFORMATEXTENSIBLE, tag `0xfffe`) out of a CPK
  archive, mono and stereo alike.
- `at9ref.c`: decodes one RIFF file with LibAtrac9 to raw interleaved 16-bit little-endian samples. Build it with
  `cc -O2 -ffp-contract=off at9ref.c LibAtrac9/C/src/*.c -I LibAtrac9/C/src -lm`; without `-ffp-contract=off`,
  clang fuses multiply-adds that Rust does not, and a few samples differ by one.

`tests/reference.rs` compares the crate with `at9ref` on a directory of `x.at9` and `x.pcm` pairs named by
`MURAMASA_AT9_DIR`. The game's files stay out of the repository.
