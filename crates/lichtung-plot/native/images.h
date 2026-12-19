// Private ABI between the Rust device implementation and the encoders.
// Pixels must be tightly packed straight RGB(A)8, exactly width*height*channels
// bytes, borrowed for the call. Each metadata slice is also borrowed. On
// success copy the output and release it with the matching _free function.
// On error (-1), the optional error buffer receives a NUL-terminated message.
#pragma once
#include <stddef.h>
#include <stdint.h>

static inline int valid_size(uint32_t width, uint32_t height) {
    return width && height && width <= 32768 && height <= 32768 && (uint64_t)width * height <= 100000000;
}

typedef struct ModernAvifFrame {
    const uint8_t *rgba;
    uint32_t width;
    uint32_t height;
    uint64_t duration_ticks;
} ModernAvifFrame;

typedef enum ModernAvifPixelFormat {
    MODERN_AVIF_PIXEL_FORMAT_YUV444 = 1,
    MODERN_AVIF_PIXEL_FORMAT_YUV422 = 2,
    MODERN_AVIF_PIXEL_FORMAT_YUV420 = 3,
    MODERN_AVIF_PIXEL_FORMAT_YUV400 = 4,
} ModernAvifPixelFormat;

typedef struct ModernAvifOptions {
    int32_t quality;
    int32_t quality_alpha;
    int32_t speed;
    int32_t max_threads;
    int32_t pixel_format;
    int32_t ignore_alpha;
    uint16_t color_primaries;
    uint16_t transfer_characteristics;
    uint16_t matrix_coefficients;
    int32_t full_range;
    int32_t single_image;
    uint64_t timescale;
    int32_t repetition_count;
    const uint8_t *icc_ptr;
    size_t icc_len;
    const uint8_t *exif_ptr;
    size_t exif_len;
    const uint8_t *xmp_ptr;
    size_t xmp_len;
    uint32_t pasp_h_spacing;
    uint32_t pasp_v_spacing;
} ModernAvifOptions;

// Set single_image=1 for stills and collection pages. Sequences use
// single_image=0, positive ticks and a timescale, repetitions=-1 for infinite.
int modern_avif_encode(const ModernAvifFrame *frames, size_t count, const ModernAvifOptions *opts,
                       uint8_t **out_ptr, size_t *out_len, char *err_buf, size_t err_cap);
int modern_avif_encode_collection(const ModernAvifFrame *frames, size_t count, size_t primary,
                                  const ModernAvifOptions *opts, uint8_t **out_ptr, size_t *out_len,
                                  char *err_buf, size_t err_cap);
void modern_avif_free(uint8_t *ptr);
int modern_jp2_encode(const uint8_t *pixels, uint32_t width, uint32_t height, uint32_t channels,
                      int32_t reversible, float lossy_ratio, const uint8_t *icc_ptr, size_t icc_len,
                      uint8_t **out_ptr, size_t *out_len, char *err_buf, size_t err_cap);
void modern_jp2_free(uint8_t *ptr);
