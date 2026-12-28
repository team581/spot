#include <stddef.h>
#include <stdint.h>
#include <x264.h>

x264_t *spot_encoder(int width, int height) {
    x264_param_t p;
    if (x264_param_default_preset(&p, "ultrafast", "zerolatency") < 0)
        return NULL;
    p.i_width = width;
    p.i_height = height;
    p.i_threads = 1;
    p.i_fps_num = 30;
    p.i_fps_den = 1;
    p.i_keyint_max = 30;
    p.i_bframe = 0;
    p.b_annexb = 1;
    p.b_repeat_headers = 1;
    p.rc.i_rc_method = X264_RC_ABR;
    p.rc.i_bitrate = 1500;
    p.vui.b_fullrange = 1;
    p.i_log_level = X264_LOG_WARNING;
    if (x264_param_apply_profile(&p, "baseline") < 0)
        return NULL;
    return x264_encoder_open(&p);
}

int spot_encode(x264_t *encoder, uint8_t *gray, uint8_t *neutral, int width,
                int64_t pts, int force_idr, uint8_t **data, int *key) {
    x264_picture_t in, out;
    x264_picture_init(&in);
    in.i_pts = pts;
    in.i_type = force_idr ? X264_TYPE_IDR : X264_TYPE_AUTO;
    in.img.i_csp = X264_CSP_I420;
    in.img.i_plane = 3;
    in.img.plane[0] = gray;
    in.img.plane[1] = in.img.plane[2] = neutral;
    in.img.i_stride[0] = width;
    in.img.i_stride[1] = in.img.i_stride[2] = width / 2;
    x264_nal_t *nals;
    int count;
    int size = x264_encoder_encode(encoder, &nals, &count, &in, &out);
    if (size > 0) {
        *data = nals[0].p_payload;
        *key = out.b_keyframe;
    }
    return size;
}
