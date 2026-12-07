/* Sola OS : petit décodeur AAC (dont l'AAC-ELD de la recopie de l'iPhone) autour de FFmpeg.
 * Compilé par scripts/build-aac.sh avec une version de FFmpeg réduite au décodeur AAC (LGPL 2.1+),
 * liée statiquement dans sola_aac.dll. Interface :
 *   sola_aac_open(config, taille, fréquence, canaux)  -> décodeur (ou NULL)
 *   sola_aac_decode(décodeur, trame, taille, sortie, max) -> échantillons par canal écrits
 *        (stéréo entrelacé, flottants), ou < 0 en cas d'erreur
 *   sola_aac_close(décodeur)
 */
#include <libavcodec/avcodec.h>
#include <libavutil/channel_layout.h>
#include <libavutil/mem.h>
#include <stdlib.h>
#include <string.h>

#define EXPORT __declspec(dllexport)

typedef struct {
    AVCodecContext *ctx;
    AVPacket *pkt;
    AVFrame *frame;
} SolaAac;

EXPORT void sola_aac_close(void *h) {
    SolaAac *s = h;
    if (!s) return;
    av_frame_free(&s->frame);
    av_packet_free(&s->pkt);
    avcodec_free_context(&s->ctx);
    free(s);
}

EXPORT void *sola_aac_open(const unsigned char *config, int config_len, int rate, int channels) {
    const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_AAC);
    if (!codec || config_len <= 0) return NULL;
    SolaAac *s = calloc(1, sizeof(SolaAac));
    if (!s) return NULL;
    s->ctx = avcodec_alloc_context3(codec);
    s->pkt = av_packet_alloc();
    s->frame = av_frame_alloc();
    if (!s->ctx || !s->pkt || !s->frame) goto fail;
    s->ctx->extradata = av_mallocz(config_len + AV_INPUT_BUFFER_PADDING_SIZE);
    if (!s->ctx->extradata) goto fail;
    memcpy(s->ctx->extradata, config, config_len);
    s->ctx->extradata_size = config_len;
    s->ctx->sample_rate = rate;
    av_channel_layout_default(&s->ctx->ch_layout, channels);
    if (avcodec_open2(s->ctx, codec, NULL) < 0) goto fail;
    return s;
fail:
    sola_aac_close(s);
    return NULL;
}

static float sample(const AVFrame *f, int ch, int i) {
    int n = f->ch_layout.nb_channels;
    if (ch >= n) ch = n - 1; /* mono : même son des deux côtés */
    switch (f->format) {
    case AV_SAMPLE_FMT_FLTP: return ((const float *)f->extended_data[ch])[i];
    case AV_SAMPLE_FMT_FLT: return ((const float *)f->data[0])[i * n + ch];
    case AV_SAMPLE_FMT_S16P: return ((const short *)f->extended_data[ch])[i] / 32768.0f;
    case AV_SAMPLE_FMT_S16: return ((const short *)f->data[0])[i * n + ch] / 32768.0f;
    default: return 0.0f;
    }
}

EXPORT int sola_aac_decode(void *h, const unsigned char *data, int len, float *out, int max_samples) {
    SolaAac *s = h;
    if (!s || len <= 0) return -1;
    if (av_new_packet(s->pkt, len) < 0) return -1;
    memcpy(s->pkt->data, data, len);
    int r = avcodec_send_packet(s->ctx, s->pkt);
    av_packet_unref(s->pkt);
    if (r < 0) return r;
    int total = 0;
    while (avcodec_receive_frame(s->ctx, s->frame) == 0) {
        int n = s->frame->nb_samples;
        if (s->frame->ch_layout.nb_channels > 0) {
            for (int i = 0; i < n && total < max_samples; i++, total++) {
                out[total * 2] = sample(s->frame, 0, i);
                out[total * 2 + 1] = sample(s->frame, 1, i);
            }
        }
        av_frame_unref(s->frame);
    }
    return total;
}
