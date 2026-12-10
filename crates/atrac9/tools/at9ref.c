/* Reference decoder for tests: decodes an ATRAC9 RIFF file with LibAtrac9 (MIT) to raw interleaved s16le. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "libatrac9.h"
static unsigned u32(const unsigned char *p) { return p[0] | p[1] << 8 | p[2] << 16 | (unsigned)p[3] << 24; }
int main(int argc, char **argv) {
    FILE *f = fopen(argv[1], "rb"); fseek(f, 0, SEEK_END); long n = ftell(f); rewind(f);
    unsigned char *b = malloc(n); fread(b, 1, n, f); fclose(f);
    unsigned char *config = 0, *data = 0; unsigned dlen = 0;
    for (long i = 12; i + 8 <= n;) {
        unsigned len = u32(b + i + 4);
        if (!memcmp(b + i, "fmt ", 4)) config = b + i + 8 + 44;
        if (!memcmp(b + i, "data", 4)) { data = b + i + 8; dlen = len; }
        i += 8 + len + (len & 1);
    }
    void *h = Atrac9GetHandle();
    if (!config || !data || Atrac9InitDecoder(h, config)) { fprintf(stderr, "bad file\n"); return 1; }
    Atrac9CodecInfo info; Atrac9GetCodecInfo(h, &info);
    fprintf(stderr, "ch %d rate %d superframe %d frames %d samples %d\n", info.channels, info.samplingRate,
            info.superframeSize, info.framesInSuperframe, info.frameSamples);
    short *pcm = malloc(sizeof(short) * info.channels * info.frameSamples);
    FILE *o = fopen(argv[2], "wb");
    unsigned at = 0;
    while (at + info.superframeSize <= dlen) {
        unsigned superframe = at;
        for (int k = 0; k < info.framesInSuperframe; k++) {
            int used = 0;
            if (Atrac9Decode(h, data + at, pcm, &used)) { fprintf(stderr, "decode error at %u\n", at); return 1; }
            fwrite(pcm, sizeof(short), info.channels * info.frameSamples, o);
            at += used;
        }
        /* A superframe may end with padding: the next starts at its boundary. */
        at = superframe + info.superframeSize;
    }
    fclose(o);
    return 0;
}
