#include "images.h"
#include <openjpeg.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct MemStream {
    uint8_t *buf;
    size_t len;
    size_t cap;
    size_t pos;
} MemStream;

static int mem_ensure(MemStream *ms, size_t needed) {
    if (needed <= ms->cap) {
        return 1;
    }
    size_t next_cap = ms->cap ? ms->cap : 4096U;
    while (next_cap < needed) {
        if (next_cap > (SIZE_MAX / 2U)) {
            return 0;
        }
        next_cap *= 2U;
    }
    uint8_t *next = (uint8_t *)realloc(ms->buf, next_cap);
    if (next == NULL) {
        return 0;
    }
    if (next_cap > ms->cap) {
        memset(next + ms->cap, 0, next_cap - ms->cap);
    }
    ms->buf = next;
    ms->cap = next_cap;
    return 1;
}

static OPJ_SIZE_T mem_write(void *p_buffer, OPJ_SIZE_T p_nb_bytes, void *p_user_data) {
    MemStream *ms = (MemStream *)p_user_data;
    if (p_nb_bytes == 0) {
        return 0;
    }
    if (ms->pos > SIZE_MAX - (size_t)p_nb_bytes) {
        return (OPJ_SIZE_T)-1;
    }
    size_t end = ms->pos + (size_t)p_nb_bytes;
    if (!mem_ensure(ms, end)) {
        return (OPJ_SIZE_T)-1;
    }
    memcpy(ms->buf + ms->pos, p_buffer, (size_t)p_nb_bytes);
    ms->pos = end;
    if (ms->pos > ms->len) {
        ms->len = ms->pos;
    }
    return p_nb_bytes;
}

static OPJ_OFF_T mem_skip(OPJ_OFF_T p_nb_bytes, void *p_user_data) {
    MemStream *ms = (MemStream *)p_user_data;
    if (p_nb_bytes < 0) {
        uint64_t back = (uint64_t)(-(p_nb_bytes + 1)) + 1;
        if (back > ms->pos) {
            return -1;
        }
        ms->pos -= (size_t)back;
        return p_nb_bytes;
    }
    if ((uint64_t)p_nb_bytes > SIZE_MAX)
        return -1;
    size_t fwd = (size_t)p_nb_bytes;
    if (ms->pos > SIZE_MAX - fwd) {
        return -1;
    }
    size_t end = ms->pos + fwd;
    if (!mem_ensure(ms, end)) {
        return -1;
    }
    ms->pos = end;
    if (ms->pos > ms->len) {
        ms->len = ms->pos;
    }
    return p_nb_bytes;
}

static OPJ_BOOL mem_seek(OPJ_OFF_T p_nb_bytes, void *p_user_data) {
    MemStream *ms = (MemStream *)p_user_data;
    if (p_nb_bytes < 0 || (uint64_t)p_nb_bytes > SIZE_MAX) {
        return OPJ_FALSE;
    }
    size_t target = (size_t)p_nb_bytes;
    if (!mem_ensure(ms, target)) {
        return OPJ_FALSE;
    }
    ms->pos = target;
    if (ms->pos > ms->len) {
        ms->len = ms->pos;
    }
    return OPJ_TRUE;
}

typedef struct ErrSink {
    char *buf;
    size_t cap;
} ErrSink;

static void opj_err_callback(const char *msg, void *client_data) {
    ErrSink *sink = (ErrSink *)client_data;
    if (sink == NULL || sink->buf == NULL || sink->cap == 0 || msg == NULL) {
        return;
    }
    if (sink->buf[0] == '\0') {
        snprintf(sink->buf, sink->cap, "%s", msg);
        size_t n = strlen(sink->buf);
        while (n > 0 && (sink->buf[n - 1] == '\n' || sink->buf[n - 1] == '\r')) {
            sink->buf[--n] = '\0';
        }
    }
}

static void opj_noop_callback(const char *msg, void *client_data) {
    (void)msg;
    (void)client_data;
}

int modern_jp2_encode(const uint8_t *pixels, uint32_t width, uint32_t height, uint32_t channels,
                      int32_t reversible, float lossy_ratio, const uint8_t *icc_ptr, size_t icc_len,
                      uint8_t **out_ptr, size_t *out_len, char *err_buf, size_t err_cap) {
    if (!out_ptr || !out_len)
        return -1;
    *out_ptr = NULL;
    *out_len = 0;
    if (!pixels || !valid_size(width, height) || (channels != 3 && channels != 4) ||
        (reversible ? lossy_ratio != 0 : (!isfinite(lossy_ratio) || lossy_ratio <= 1))) {
        if (err_buf != NULL && err_cap > 0) {
            snprintf(err_buf, err_cap, "invalid arguments to modern_jp2_encode");
        }
        return -1;
    }
    if (icc_len && (!icc_ptr || icc_len < 128 || icc_len > UINT32_MAX - 128 ||
                    memcmp(icc_ptr + 16, "RGB ", 4) || memcmp(icc_ptr + 36, "acsp", 4))) {
        if (err_buf && err_cap)
            snprintf(err_buf, err_cap, "JP2 requires an RGB ICC profile");
        return -1;
    }
    if (err_buf != NULL && err_cap > 0) {
        err_buf[0] = '\0';
    }

    opj_cparameters_t params;
    opj_set_default_encoder_parameters(&params);

    uint32_t min_dim = width < height ? width : height;
    int numres = 1;
    while (numres < 6 && (1U << numres) <= min_dim) {
        numres++;
    }
    params.numresolution = numres;
    params.tcp_numlayers = 1;
    params.cp_disto_alloc = 1;
    params.tcp_mct = 1;
    if (reversible != 0) {
        params.irreversible = 0;
        params.tcp_rates[0] = 0.0f;
    } else {
        params.irreversible = 1;
        params.tcp_rates[0] = lossy_ratio;
    }

    opj_image_cmptparm_t cmptparm[4];
    memset(cmptparm, 0, sizeof(cmptparm));
    for (uint32_t c = 0; c < channels; c++) {
        cmptparm[c].dx = 1;
        cmptparm[c].dy = 1;
        cmptparm[c].w = width;
        cmptparm[c].h = height;
        cmptparm[c].x0 = 0;
        cmptparm[c].y0 = 0;
        cmptparm[c].prec = 8;
        cmptparm[c].sgnd = 0;
    }

    opj_image_t *image = opj_image_create(channels, cmptparm, OPJ_CLRSPC_SRGB);
    if (image == NULL) {
        if (err_buf != NULL && err_cap > 0) {
            snprintf(err_buf, err_cap, "opj_image_create failed");
        }
        return -1;
    }
    image->x0 = 0;
    image->y0 = 0;
    image->x1 = width;
    image->y1 = height;

    size_t pixel_count = (size_t)width * (size_t)height;
    for (size_t i = 0; i < pixel_count; i++) {
        const uint8_t *px = pixels + i * (size_t)channels;
        image->comps[0].data[i] = (OPJ_INT32)px[0];
        image->comps[1].data[i] = (OPJ_INT32)px[1];
        image->comps[2].data[i] = (OPJ_INT32)px[2];
        if (channels == 4) {
            image->comps[3].data[i] = (OPJ_INT32)px[3];
        }
    }
    if (channels == 4) {
        /* Unassociated (straight) opacity channel triggers JP2 cdef typ=1, asoc=0. */
        image->comps[3].alpha = 1;
    }

    if (icc_ptr != NULL && icc_len > 0) {
        uint8_t *icc_copy = (uint8_t *)malloc(icc_len);
        if (icc_copy == NULL) {
            opj_image_destroy(image);
            if (err_buf != NULL && err_cap > 0) {
                snprintf(err_buf, err_cap, "ICC allocation failed");
            }
            return -1;
        }
        memcpy(icc_copy, icc_ptr, icc_len);
        image->icc_profile_buf = icc_copy;
        image->icc_profile_len = (OPJ_UINT32)icc_len;
    }

    opj_codec_t *codec = opj_create_compress(OPJ_CODEC_JP2);
    if (codec == NULL) {
        opj_image_destroy(image);
        if (err_buf != NULL && err_cap > 0) {
            snprintf(err_buf, err_cap, "opj_create_compress failed");
        }
        return -1;
    }

    ErrSink sink = {err_buf, err_cap};
    opj_set_error_handler(codec, opj_err_callback, &sink);
    opj_set_warning_handler(codec, opj_noop_callback, NULL);
    opj_set_info_handler(codec, opj_noop_callback, NULL);

    if (!opj_setup_encoder(codec, &params, image)) {
        if (err_buf != NULL && err_cap > 0 && err_buf[0] == '\0') {
            snprintf(err_buf, err_cap, "opj_setup_encoder failed");
        }
        opj_destroy_codec(codec);
        opj_image_destroy(image);
        return -1;
    }

    MemStream ms;
    memset(&ms, 0, sizeof(ms));
    opj_stream_t *stream = opj_stream_create(OPJ_J2K_STREAM_CHUNK_SIZE, OPJ_FALSE);
    if (stream == NULL) {
        opj_destroy_codec(codec);
        opj_image_destroy(image);
        if (err_buf != NULL && err_cap > 0) {
            snprintf(err_buf, err_cap, "opj_stream_create failed");
        }
        return -1;
    }
    opj_stream_set_user_data(stream, &ms, NULL);
    opj_stream_set_write_function(stream, mem_write);
    opj_stream_set_skip_function(stream, mem_skip);
    opj_stream_set_seek_function(stream, mem_seek);

    OPJ_BOOL ok = opj_start_compress(codec, image, stream) && opj_encode(codec, stream) &&
                  opj_end_compress(codec, stream);

    opj_stream_destroy(stream);
    opj_destroy_codec(codec);
    opj_image_destroy(image);

    if (!ok || ms.buf == NULL || ms.len == 0) {
        free(ms.buf);
        if (err_buf != NULL && err_cap > 0 && err_buf[0] == '\0') {
            snprintf(err_buf, err_cap, "OpenJPEG JP2 compression failed");
        }
        return -1;
    }

    *out_ptr = ms.buf;
    *out_len = ms.len;
    return 0;
}

void modern_jp2_free(uint8_t *ptr) { free(ptr); }
