// SPDX-License-Identifier: GPL-2.0-or-later
// Bridge for the UHF downlink frame codec from tetrapol-kit.
#include <stdint.h>
#include <string.h>
#include <tetrapol/frame.h>
#include <tetrapol/tetrapol.h>
#include <tetrapol/bit_utils.h>
int log_global_lvl = -1;
#define API

API int pol_fcs(const uint8_t *p, int n) {
    return n>=3 && n<=72 && check_fcs(p,8*n);
}

// Raw hard decisions after the 8-bit header. One record per CRC candidate.
// Record fields: type (1 voice, 2 data), SCR, errors, FN, payload.
API int pol_decode(const uint8_t *in, int scr, uint8_t *out) {
    if(scr < -1 || scr > 127) return -1;
    uint8_t data[152];
    unsigned bit=0;
    for(int i=0;i<152;i++) data[i]=(bit^=(in[i]&1));
    frame_decoder_t *fd=frame_decoder_create(TETRAPOL_BAND_UHF,0,FRAME_TYPE_AUTO);
    if(!fd) return -1;
    int n=0;
    for(int s=(scr<0?0:scr); s<=(scr<0?127:scr); s++) {
        frame_t f={0};
        frame_decoder_set_scr(fd,s);
        frame_decoder_decode(fd,&f,data);
        if(f.broken) continue;
        memset(out,0,124);
        out[0]=1+f.fr_type;
        out[1]=s;
        out[2]=f.bits_fixed;
        if(f.fr_type==FRAME_TYPE_DATA) {
            if(f.data.zero[0] || f.data.zero[1]) continue;
            out[3]=f.data.data[0]+2*f.data.data[1];
            pack_bits(out+4,f.data.data+2,0,64);
        } else {
            memcpy(out+4,f.voice.voice1,20);
            memcpy(out+24,f.voice.voice2,100);
        }
        out+=124;
        n++;
    }
    frame_decoder_destroy(fd);
    return n;
}

// Only for offline tests. Produces 160 unpacked bits in memory.
API int pol_vector(uint8_t *out, int scr, int fn, const uint8_t *in) {
    if(scr<0 || scr>127 || fn>3 || fn< -1) return -1;
    frame_encoder_t *fe=frame_encoder_create(TETRAPOL_BAND_UHF,scr,DIR_DOWNLINK);
    if(!fe) return -1;
    frame_t fr={0};
    uint8_t packed[24]={0};
    if(fn<0) {
        fr.fr_type=FRAME_TYPE_VOICE;
        memcpy(fr.voice.voice1,in,20);
        memcpy(fr.voice.voice2,in+20,100);
    } else {
        fr.fr_type=FRAME_TYPE_DATA;
        fr.data.data[0]=fn&1;
        fr.data.data[1]=fn>>1;
        for(int i=0;i<64;i++) fr.data.data[2+i]=(in[i/8]>>(i%8))&1;
    }
    int rc=frame_encoder_encode(fe,packed,&fr);
    frame_encoder_destroy(fe);
    for(int i=0;i<160;i++) out[i]=(packed[i/8]>>(i%8))&1;
    return rc;
}
