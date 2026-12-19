// Standalone smoke test for the private ABI; see native/README.md.
// Run in an empty temporary directory with an sRGB ICC profile as argv[1].
#include "images.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

static char error[512];
static uint8_t *data;
static size_t len;

static void save(int result, const char *path, void (*release)(uint8_t *)) {
    if (result) {
        fprintf(stderr, "%s: %s\n", path, error);
        exit(1);
    }
    assert(data && len);
    FILE *file = fopen(path, "wb");
    assert(file && fwrite(data, 1, len, file) == len && fclose(file) == 0);
    release(data);
    data = NULL;
    len = 0;
}

int main(int argc, char **argv) {
    assert(argc == 2);
    uint8_t profile[65536];
    FILE *icc = fopen(argv[1], "rb");
    assert(icc);
    size_t size = fread(profile, 1, sizeof(profile), icc);
    assert(feof(icc) && fclose(icc) == 0);

    enum { w = 65, h = 33, n = w * h };
    uint8_t a[4 * n], b[4 * n], rgb[3 * n];
    for (int i = 0; i < n; i++) {
        a[4 * i] = rgb[3 * i] = i % 2 ? 0 : 255;
        a[4 * i + 1] = rgb[3 * i + 1] = 0;
        a[4 * i + 2] = rgb[3 * i + 2] = i % 2 ? 255 : 0;
        a[4 * i + 3] = (i % 4 == 3) ? 255 : (i % 4) * 64;
        b[4 * i] = b[4 * i + 1] = 0;
        b[4 * i + 2] = b[4 * i + 3] = 255;
    }
    ModernAvifFrame pages[] = {{a, w, h, 200}, {b, h, w, 350}, {a, w, h, 200}};
    ModernAvifOptions opts = {.quality = 100,
                              .quality_alpha = 100,
                              .speed = 6,
                              .max_threads = 1,
                              .pixel_format = MODERN_AVIF_PIXEL_FORMAT_YUV444,
                              .color_primaries = 1,
                              .transfer_characteristics = 13,
                              .matrix_coefficients = 0,
                              .full_range = 1,
                              .single_image = 1};
    save(modern_avif_encode(pages, 1, &opts, &data, &len, error, sizeof(error)), "a.avif", modern_avif_free);
    assert(modern_avif_encode_collection(pages, 3, 3, &opts, &data, &len, error, sizeof(error)) && !data &&
           !len);
    save(modern_avif_encode_collection(pages, 3, 1, &opts, &data, &len, error, sizeof(error)), "aba.avif",
         modern_avif_free);

    opts.single_image = 0;
    opts.timescale = 1000;
    opts.repetition_count = 2;
    assert(modern_avif_encode(pages, 2, &opts, &data, &len, error, sizeof(error)) && !data && !len);
    pages[1].width = w;
    pages[1].height = h;
    save(modern_avif_encode(pages, 2, &opts, &data, &len, error, sizeof(error)), "ab.avif", modern_avif_free);
    save(modern_avif_encode(pages, 1, &opts, &data, &len, error, sizeof(error)), "one.avif",
         modern_avif_free);
    pages[1].duration_ticks = (uint64_t)UINT32_MAX + 1;
    assert(modern_avif_encode(pages, 2, &opts, &data, &len, error, sizeof(error)) && !data && !len);

    pages[1].duration_ticks = 350;
    opts.quality = 75;
    opts.matrix_coefficients = 6;
    opts.pixel_format = MODERN_AVIF_PIXEL_FORMAT_YUV420;
    save(modern_avif_encode(pages, 2, &opts, &data, &len, error, sizeof(error)), "lossy.avif",
         modern_avif_free);
    opts.single_image = 1;
    opts.icc_ptr = profile;
    opts.icc_len = size;
    static const uint8_t tiff[] = {'I', 'I', 42, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0};
    static const uint8_t xmp[] = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"></x:xmpmeta>";
    opts.exif_ptr = tiff;
    opts.exif_len = sizeof(tiff);
    opts.xmp_ptr = xmp;
    opts.xmp_len = sizeof(xmp) - 1;
    opts.pasp_h_spacing = 3;
    opts.pasp_v_spacing = 2;
    const char *files[] = {"444.avif", "422.avif", "420.avif", "400.avif"};
    for (int i = 0; i < 4; ++i) {
        opts.pixel_format = i + 1;
        save(modern_avif_encode(pages, 1, &opts, &data, &len, error, sizeof(error)), files[i],
             modern_avif_free);
    }
    save(modern_avif_encode_collection(pages, 3, 2, &opts, &data, &len, error, sizeof(error)),
         "metadata.avif", modern_avif_free);
    save(modern_jp2_encode(rgb, w, h, 3, 1, 0, NULL, 0, &data, &len, error, sizeof(error)), "rgb.jp2",
         modern_jp2_free);
    save(modern_jp2_encode(a, w, h, 4, 1, 0, NULL, 0, &data, &len, error, sizeof(error)), "rgba.jp2",
         modern_jp2_free);
    save(modern_jp2_encode(a, w, h, 4, 1, 0, profile, size, &data, &len, error, sizeof(error)), "icc.jp2",
         modern_jp2_free);
    save(modern_jp2_encode(rgb, w, h, 3, 0, 10, profile, size, &data, &len, error, sizeof(error)),
         "rgb-icc.jp2", modern_jp2_free);
    save(modern_jp2_encode(a, w, h, 4, 0, 10, NULL, 0, &data, &len, error, sizeof(error)), "lossy.jp2",
         modern_jp2_free);
    assert(modern_jp2_encode(a, w, h, 4, 1, 10, NULL, 0, &data, &len, error, sizeof(error)) && !data && !len);
}
