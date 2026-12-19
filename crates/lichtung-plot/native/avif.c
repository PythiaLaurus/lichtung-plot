#include "images.h"
#include <avif/avif.h>
#include <stdint.h>
#include <stdio.h>

static void write_msg(char *err_buf, size_t err_cap, const char *msg) {
    if (err_buf != NULL && err_cap > 0) {
        snprintf(err_buf, err_cap, "%s", msg);
    }
}

static avifPixelFormat map_pixel_format(int32_t fmt) {
    switch (fmt) {
    case MODERN_AVIF_PIXEL_FORMAT_YUV444:
        return AVIF_PIXEL_FORMAT_YUV444;
    case MODERN_AVIF_PIXEL_FORMAT_YUV422:
        return AVIF_PIXEL_FORMAT_YUV422;
    case MODERN_AVIF_PIXEL_FORMAT_YUV420:
        return AVIF_PIXEL_FORMAT_YUV420;
    case MODERN_AVIF_PIXEL_FORMAT_YUV400:
        return AVIF_PIXEL_FORMAT_YUV400;
    default:
        return AVIF_PIXEL_FORMAT_NONE;
    }
}

static void write_err(char *err_buf, size_t err_cap, const char *stage, avifResult res,
                      const avifDiagnostics *diag) {
    if (err_buf == NULL || err_cap == 0) {
        return;
    }
    if (diag != NULL && diag->error[0] != '\0') {
        snprintf(err_buf, err_cap, "%s: %s (%s)", stage, avifResultToString(res), diag->error);
    } else {
        snprintf(err_buf, err_cap, "%s: %s", stage, avifResultToString(res));
    }
}

static int validate(const ModernAvifFrame *frames, size_t count, const ModernAvifOptions *opts,
                    size_t primary, int collection, char *err_buf, size_t err_cap) {
    if (!frames || !opts || count == 0 || count > UINT32_MAX || primary >= count ||
        (collection && (!opts->single_image || count > UINT16_MAX)) ||
        (!collection && opts->single_image && count != 1)) {
        write_msg(err_buf, err_cap, "invalid AVIF frame count, mode or primary index");
        return -1;
    }
    if (map_pixel_format(opts->pixel_format) == AVIF_PIXEL_FORMAT_NONE ||
        (opts->matrix_coefficients == AVIF_MATRIX_COEFFICIENTS_IDENTITY &&
         (!opts->full_range || opts->pixel_format != MODERN_AVIF_PIXEL_FORMAT_YUV444))) {
        write_msg(err_buf, err_cap, "invalid AVIF pixel format, range or matrix");
        return -1;
    }
    if (opts->quality < 0 || opts->quality > 100 || opts->quality_alpha < 0 || opts->quality_alpha > 100 ||
        opts->speed < 0 || opts->speed > 10 || opts->max_threads < 1 || opts->max_threads > 64) {
        write_msg(err_buf, err_cap, "invalid AVIF quality, speed or thread count");
        return -1;
    }
    if (!opts->single_image && (opts->timescale == 0 || opts->timescale > UINT32_MAX ||
                                opts->repetition_count < AVIF_REPETITION_COUNT_INFINITE)) {
        write_msg(err_buf, err_cap, "invalid AVIF timescale or repetition count");
        return -1;
    }
    if ((!opts->exif_ptr && opts->exif_len) || (!opts->icc_ptr && opts->icc_len) ||
        (!opts->xmp_ptr && opts->xmp_len) || opts->exif_len > UINT32_MAX - 4 ||
        opts->icc_len > UINT32_MAX - 12 || opts->xmp_len > UINT32_MAX ||
        (!opts->pasp_h_spacing != !opts->pasp_v_spacing)) {
        write_msg(err_buf, err_cap, "invalid AVIF metadata or pixel aspect ratio");
        return -1;
    }
    uint64_t total = 0;
    for (size_t i = 0; i < count; ++i) {
        const ModernAvifFrame *f = frames + i;
        if (!f->rgba || !valid_size(f->width, f->height) ||
            (!opts->single_image && (f->width != frames->width || f->height != frames->height))) {
            if (err_buf && err_cap)
                snprintf(err_buf, err_cap, "invalid AVIF frame %zu dimensions or buffer", i);
            return -1;
        }
        if (!opts->single_image) {
            if (!f->duration_ticks || f->duration_ticks > UINT32_MAX) {
                if (err_buf && err_cap)
                    snprintf(err_buf, err_cap, "AVIF frame %zu duration exceeds sample_delta range", i);
                return -1;
            }
            total += f->duration_ticks; // Both count and delta fit 32 bits.
        }
    }
    if (!opts->single_image && opts->repetition_count >= 0 &&
        total > (UINT64_MAX - 1) / ((uint64_t)opts->repetition_count + 1)) {
        write_msg(err_buf, err_cap, "AVIF repeated duration exceeds container range");
        return -1;
    }
    return 0;
}

static avifEncoder *new_encoder(const ModernAvifOptions *opts) {
    avifEncoder *encoder = avifEncoderCreate();
    if (encoder) {
        encoder->codecChoice = AVIF_CODEC_CHOICE_AOM;
        encoder->quality = opts->quality;
        encoder->qualityAlpha = opts->quality_alpha;
        encoder->speed = opts->speed;
        encoder->maxThreads = opts->max_threads;
        if (!opts->single_image) {
            encoder->timescale = opts->timescale;
            encoder->repetitionCount = opts->repetition_count;
        }
    }
    return encoder;
}

static avifResult prepare(avifImage *image, const ModernAvifFrame *frame, const ModernAvifOptions *opts,
                          int metadata) {
    image->colorPrimaries = opts->color_primaries;
    image->transferCharacteristics = opts->transfer_characteristics;
    image->matrixCoefficients = opts->matrix_coefficients;
    image->yuvRange = opts->full_range ? AVIF_RANGE_FULL : AVIF_RANGE_LIMITED;
    image->alphaPremultiplied = AVIF_FALSE;
    if (opts->pasp_h_spacing) {
        image->transformFlags |= AVIF_TRANSFORM_PASP;
        image->pasp.hSpacing = opts->pasp_h_spacing;
        image->pasp.vSpacing = opts->pasp_v_spacing;
    }
    avifResult result = AVIF_RESULT_OK;
    if (opts->icc_len)
        result = avifImageSetProfileICC(image, opts->icc_ptr, opts->icc_len);
    if (result == AVIF_RESULT_OK && metadata && opts->exif_len)
        result = avifImageSetMetadataExif(image, opts->exif_ptr, opts->exif_len);
    if (result == AVIF_RESULT_OK && metadata && opts->xmp_len)
        result = avifImageSetMetadataXMP(image, opts->xmp_ptr, opts->xmp_len);
    if (result != AVIF_RESULT_OK)
        return result;

    avifRGBImage rgb;
    avifRGBImageSetDefaults(&rgb, image);
    rgb.format = AVIF_RGB_FORMAT_RGBA;
    rgb.depth = 8;
    rgb.alphaPremultiplied = AVIF_FALSE;
    rgb.ignoreAlpha = opts->ignore_alpha ? AVIF_TRUE : AVIF_FALSE;
    rgb.avoidLibYUV = AVIF_TRUE;
    rgb.pixels = (uint8_t *)(uintptr_t)frame->rgba;
    rgb.rowBytes = frame->width * 4U;
    return avifImageRGBToYUV(image, &rgb);
}

static int encode(const ModernAvifFrame *frames, size_t count, size_t primary, int collection,
                  const ModernAvifOptions *opts, uint8_t **out_ptr, size_t *out_len, char *err_buf,
                  size_t err_cap) {
    if (!out_ptr || !out_len)
        return -1;
    *out_ptr = NULL;
    *out_len = 0;
    if (validate(frames, count, opts, primary, collection, err_buf, err_cap))
        return -1;

    avifEncoder *encoder = new_encoder(opts);
    if (!encoder) {
        write_msg(err_buf, err_cap, "avifEncoderCreate failed");
        return -1;
    }
    avifRWData raw = AVIF_DATA_EMPTY;
    int status = -1;
    for (size_t i = 0; i < count; ++i) {
        avifEncoder *page = collection ? new_encoder(opts) : encoder;
        avifImage *image =
            avifImageCreate(frames[i].width, frames[i].height, 8, map_pixel_format(opts->pixel_format));
        avifResult res = AVIF_RESULT_OUT_OF_MEMORY;
        if (image && page)
            res = prepare(image, &frames[i], opts, collection || i == 0);
        if (res == AVIF_RESULT_OK)
            res = avifEncoderAddImage(page, image, opts->single_image ? 1 : frames[i].duration_ticks,
                                      opts->single_image ? AVIF_ADD_IMAGE_FLAG_SINGLE
                                                         : AVIF_ADD_IMAGE_FLAG_NONE);
        if (image)
            avifImageDestroy(image);
        if (res == AVIF_RESULT_OK && collection)
            res = avifEncoderAppendPage(encoder, page, i == primary);
        if (res != AVIF_RESULT_OK) {
            char stage[64];
            snprintf(stage, sizeof(stage), "AVIF %s %zu", collection ? "page" : "frame", i);
            write_err(err_buf, err_cap, stage, res, page ? &page->diag : NULL);
        }
        if (collection && page)
            avifEncoderDestroy(page);
        if (res != AVIF_RESULT_OK)
            goto done;
    }
    avifResult result = avifEncoderFinish(encoder, &raw);
    if (result == AVIF_RESULT_OK && raw.data && raw.size && raw.size <= UINT32_MAX) {
        *out_ptr = raw.data;
        *out_len = raw.size;
        status = 0;
    } else {
        if (result == AVIF_RESULT_OK)
            write_msg(err_buf, err_cap, "invalid AVIF output size");
        else
            write_err(err_buf, err_cap, "avifEncoderFinish", result, &encoder->diag);
        avifRWDataFree(&raw);
    }
done:
    avifEncoderDestroy(encoder);
    return status;
}

int modern_avif_encode(const ModernAvifFrame *frames, size_t count, const ModernAvifOptions *opts,
                       uint8_t **out_ptr, size_t *out_len, char *err_buf, size_t err_cap) {
    return encode(frames, count, 0, 0, opts, out_ptr, out_len, err_buf, err_cap);
}

int modern_avif_encode_collection(const ModernAvifFrame *frames, size_t count, size_t primary,
                                  const ModernAvifOptions *opts, uint8_t **out_ptr, size_t *out_len,
                                  char *err_buf, size_t err_cap) {
    return encode(frames, count, primary, 1, opts, out_ptr, out_len, err_buf, err_cap);
}

void modern_avif_free(uint8_t *ptr) {
    if (ptr)
        avifFree(ptr);
}
