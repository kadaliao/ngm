// A narrow C face over libx264, so Rust never has to mirror x264_param_t.
#include <stdint.h>
#include <stdlib.h>
#include <x264.h>

typedef struct {
    x264_t *enc;
    x264_picture_t in, out;
    int width, height, stride;
} shim_t;

// Opens an encoder for I420 frames: CRF rate control, Rec. 709 limited range,
// keyframes only where the caller forces them, NALs length-prefixed (4 bytes),
// parameter sets only from shim_headers.
// Frames a second are fps_num / fps_den; a timestamp counts frames.
shim_t *shim_open(int width, int height, int stride, int fps_num, int fps_den, const char *preset, float crf, int threads) {
    x264_param_t p;
    if (x264_param_default_preset(&p, preset, NULL) < 0) return NULL;
    p.i_width = width;
    p.i_height = height;
    p.i_csp = X264_CSP_I420;
    p.i_fps_num = fps_num;
    p.i_fps_den = fps_den;
    p.i_timebase_num = fps_den;
    p.i_timebase_den = fps_num;
    p.b_vfr_input = 0;
    p.rc.i_rc_method = X264_RC_CRF;
    p.rc.f_rf_constant = crf;
    p.i_keyint_max = X264_KEYINT_MAX_INFINITE;
    p.i_scenecut_threshold = 0;
    p.b_open_gop = 0;
    p.b_repeat_headers = 0;
    p.b_annexb = 0;
    if (threads > 0) p.i_threads = threads;
    p.vui.i_colorprim = 1;
    p.vui.i_transfer = 1;
    p.vui.i_colmatrix = 1;
    p.vui.b_fullrange = 0;
    p.i_log_level = X264_LOG_WARNING;
    if (x264_param_apply_profile(&p, "high") < 0) return NULL;
    shim_t *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->enc = x264_encoder_open(&p);
    if (!s->enc) {
        free(s);
        return NULL;
    }
    x264_picture_init(&s->in);
    s->in.img.i_csp = X264_CSP_I420;
    s->in.img.i_plane = 3;
    s->width = width;
    s->height = height;
    s->stride = stride;
    return s;
}

// The SPS, PPS and SEI, each length-prefixed, one after another.
int shim_headers(shim_t *s, const uint8_t **data) {
    x264_nal_t *nal;
    int n;
    int size = x264_encoder_headers(s->enc, &nal, &n);
    if (size < 0 || n == 0) return -1;
    *data = nal[0].p_payload;
    return size;
}

// Encodes one I420 frame, its luma rows `stride` bytes and its chroma rows
// half that (or, with frame NULL, drains a delayed one). Returns the size of the output frame, 0 if none came out, or < 0.
// The output's NALs are contiguous; *data stays valid until the next call.
int shim_encode(shim_t *s, const uint8_t *frame, int64_t pts, int idr,
                const uint8_t **data, int64_t *out_pts, int64_t *out_dts, int *keyframe) {
    x264_nal_t *nal;
    int n;
    int size;
    if (frame) {
        int w = s->stride, h = s->height;
        s->in.img.plane[0] = (uint8_t *)frame;
        s->in.img.plane[1] = (uint8_t *)frame + w * h;
        s->in.img.plane[2] = (uint8_t *)frame + w * h + (w / 2) * (h / 2);
        s->in.img.i_stride[0] = w;
        s->in.img.i_stride[1] = w / 2;
        s->in.img.i_stride[2] = w / 2;
        s->in.i_pts = pts;
        s->in.i_type = idr ? X264_TYPE_IDR : X264_TYPE_AUTO;
        size = x264_encoder_encode(s->enc, &nal, &n, &s->in, &s->out);
    } else {
        if (!x264_encoder_delayed_frames(s->enc)) return 0;
        size = x264_encoder_encode(s->enc, &nal, &n, NULL, &s->out);
    }
    if (size <= 0) return size;
    *data = nal[0].p_payload;
    *out_pts = s->out.i_pts;
    *out_dts = s->out.i_dts;
    *keyframe = s->out.b_keyframe;
    return size;
}

int shim_delayed(shim_t *s) { return x264_encoder_delayed_frames(s->enc); }

void shim_close(shim_t *s) {
    x264_encoder_close(s->enc);
    free(s);
}
