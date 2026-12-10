/* Reference decoder for tests: decodes an ATRAC9 RIFF file with LibAtrac9 (MIT) to raw interleaved s16le.
 * Usage: at9ref in.at9 out.pcm */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "libatrac9.h"

/* LibAtrac9's bit reader looks a few bytes past a frame: the file is read into a buffer this much longer, zeroed. */
#define PAD 16

static unsigned u32(const unsigned char *p) { return p[0] | p[1] << 8 | p[2] << 16 | (unsigned)p[3] << 24; }

static int fail(const char *what, const char *path) {
    fprintf(stderr, "at9ref: %s%s%s\n", what, path ? ": " : "", path ? path : "");
    return 1;
}

int main(int argc, char **argv) {
    if (argc != 3) return fail("usage: at9ref in.at9 out.pcm", 0);
    FILE *f = fopen(argv[1], "rb");
    if (!f) return fail("cannot open", argv[1]);
    if (fseek(f, 0, SEEK_END)) return fail("cannot seek", argv[1]);
    long n = ftell(f);
    if (n < 12) return fail("not a RIFF file", argv[1]);
    rewind(f);
    unsigned char *b = calloc(1, (size_t)n + PAD);
    if (!b) return fail("out of memory", 0);
    if (fread(b, 1, (size_t)n, f) != (size_t)n) return fail("cannot read", argv[1]);
    fclose(f);

    /* Every chunk must lie inside the file; the configuration is the last four bytes of a 48-byte `fmt ` body. */
    unsigned char *config = 0, *data = 0;
    unsigned dlen = 0;
    for (long i = 12; i + 8 <= n;) {
        unsigned long len = u32(b + i + 4);
        if ((unsigned long)(n - i - 8) < len) return fail("a chunk runs past the end of the file", argv[1]);
        if (!memcmp(b + i, "fmt ", 4)) {
            if (len < 48) return fail("the fmt chunk is too short for ATRAC9", argv[1]);
            config = b + i + 8 + 44;
        }
        if (!memcmp(b + i, "data", 4)) { data = b + i + 8; dlen = (unsigned)len; }
        i += 8 + (long)len + (long)(len & 1);
    }
    void *h = Atrac9GetHandle();
    if (!h) return fail("out of memory", 0);
    if (!config || !data) return fail("no fmt or data chunk", argv[1]);
    if (Atrac9InitDecoder(h, config)) return fail("bad ATRAC9 configuration", argv[1]);
    Atrac9CodecInfo info;
    Atrac9GetCodecInfo(h, &info);
    fprintf(stderr, "ch %d rate %d superframe %d frames %d samples %d\n", info.channels, info.samplingRate,
            info.superframeSize, info.framesInSuperframe, info.frameSamples);
    short *pcm = malloc(sizeof(short) * info.channels * info.frameSamples);
    if (!pcm) return fail("out of memory", 0);
    FILE *o = fopen(argv[2], "wb");
    if (!o) return fail("cannot create", argv[2]);
    unsigned at = 0;
    while (at + info.superframeSize <= dlen) {
        unsigned superframe = at;
        for (int k = 0; k < info.framesInSuperframe; k++) {
            int used = 0;
            if (Atrac9Decode(h, data + at, pcm, &used)) { fprintf(stderr, "decode error at %u\n", at); return 1; }
            size_t count = (size_t)info.channels * info.frameSamples;
            if (fwrite(pcm, sizeof(short), count, o) != count) return fail("cannot write", argv[2]);
            at += used;
        }
        /* A superframe may end with padding: the next starts at its boundary. */
        at = superframe + info.superframeSize;
    }
    if (fclose(o)) return fail("cannot write", argv[2]);
    return 0;
}
