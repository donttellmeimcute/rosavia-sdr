// SPDX-License-Identifier: AGPL-3.0-or-later
// Downlink receiver using osmo-tetra PHY, BSCH, RM(30,14) and scrambling.
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <lower_mac/tetra_scramb.h>
#include <lower_mac/tetra_conv_enc.h>
#include <lower_mac/tetra_interleave.h>
#include <lower_mac/crc_simple.h>
#include <lower_mac/viterbi.h>
// Keep the official training sequences and the burst splitter in one TU.
#define printf(...) ((void)0)
#include <phy/tetra_burst.c>
#include <lower_mac/tetra_rm3014.c>
#undef printf
#define API
#define SLOT 510
#define RECORD 436

typedef struct {
    uint8_t buf[8192];
    int size, locked, inverse, tn, fn, missed, marker, age;
    uint32_t init;
    uint8_t *record;
} Receiver;

static uint32_t errors[65536];
static uint8_t ready;

static void syndrome(uint32_t e) {
    errors[(e ^ tetra_rm3014_compute(e>>16)) & 65535]=e;
}

static void init_rm(void) {
    if(ready) return;
    tetra_rm3014_init();
    memset(errors,255,sizeof errors);
    syndrome(0);
    for(int i=0;i<30;i++) {
        syndrome(1u<<i);
        for(int j=0;j<i;j++) {
            syndrome((1u<<i)|(1u<<j));
            for(int k=0;k<j;k++) syndrome((1u<<i)|(1u<<j)|(1u<<k));
        }
    }
    ready=1;
}

static unsigned field(const uint8_t *p,int n) {
    unsigned x=0;
    while(n--) x=(x<<1)|*p++;
    return x;
}

static int bsch(Receiver *r,uint8_t *b) {
    uint8_t deint[120],mother[320],dec[80];
    tetra_scramb_bits(SCRAMB_INIT,b,120);
    block_deinterleave(120,11,b,deint);
    memset(mother,255,sizeof mother);
    tetra_rcpc_depunct(TETRA_RCPC_PUNCT_2_3,deint,120,mother);
    viterbi_dec_sb1_wrapper(mother,dec,80);
    if(dec[0] || crc16_ccitt_bits(dec,76)!=0x1d0f) return 0; // TMO only
    int fn=field(dec+12,5);
    if(fn<1 || fn>18) return 0;
    r->tn=1+field(dec+10,2);
    r->fn=fn;
    r->init=tetra_scramb_get_init(field(dec+31,10),field(dec+41,14),field(dec+4,6));
    r->age=0;
    return 1;
}

void tp_sap_udata_ind(enum tp_sap_data_type type, int blk, const uint8_t *bits,
                      unsigned int len, void *priv) {
    Receiver *r=priv;
    uint8_t b[432];
    if(len>sizeof b) return;
    memcpy(b,bits,len);
    if(type==TPSAP_T_SB1) {
        if(bsch(r,b)) r->record[0]=1;
        return;
    }
    if(!r->locked || r->fn==18) return;
    tetra_scramb_bits(r->init,b,len);
    if(type==TPSAP_T_BBK) {
        uint32_t v=field(b,30);
        uint32_t e=errors[(v ^ tetra_rm3014_compute(v>>16)) & 65535];
        if(e==UINT32_MAX) return;
        v ^= e;
        int usage=(v>>22)&63;
        if((v>>28) && usage>3) r->marker=usage;
    } else if(r->marker && type==TPSAP_T_SCH_F) {
        r->record[0]=2;
        memcpy(r->record+4,b,432);
    } else if(r->marker && type==TPSAP_T_NDB && blk==BLK_2) {
        r->record[0]=3;
        memset(r->record+4,0,216);
        memcpy(r->record+220,b,216);
    }
}

static int match(const uint8_t *bits,const uint8_t *seq,int n,int inv,int max) {
    for(int i=0;i<n;i++)
        if((bits[i] ^ (inv && !(i&1)))!=seq[i] && --max<0) return 0;
    return 1;
}

API int state_size(void) { return sizeof(Receiver); }

// Input is one byte per bit, MSB of a dibit indicates negative phase.
// Output records [kind, slot, usage, reversed, 432 unpacked bits].
API int receive(Receiver *r, const uint8_t *in, int n, uint8_t *out, int capacity) {
    if(n<0 || n>4096 || (n&1) || r->size+n>sizeof r->buf) return -1;
    init_rm();
    memcpy(r->buf+r->size,in,n);
    r->size+=n;
    int pos=0,count=0;
    while(pos+SLOT<=r->size && count<capacity) {
        uint8_t *p=r->buf+pos;
        int seq=-1, inv=r->inverse;
        if(!r->locked) {
            if(match(p+214,y_bits,38,0,3)) inv=0;
            else if(match(p+214,y_bits,38,1,3)) inv=1;
            else { pos+=2; continue; }
            seq=TETRA_TRAIN_SYNC;
        } else if(match(p+214,y_bits,38,inv,4)) seq=TETRA_TRAIN_SYNC;
        else if(match(p+244,n_bits,22,inv,2)) seq=TETRA_TRAIN_NORM_1;
        else if(match(p+244,p_bits,22,inv,2)) seq=TETRA_TRAIN_NORM_2;
        if(seq<0 && ++r->missed>=3) {
            r->locked=0;
            continue;
        }
        if(seq>=0) {
            r->missed=0;
            uint8_t correct[SLOT];
            if(inv) {
                memcpy(correct,p,SLOT);
                for(int i=0;i<SLOT;i+=2) correct[i]^=1;
                p=correct;
            }
            r->record=out+count*RECORD;
            r->record[0]=0;
            r->marker=0;
            tetra_burst_rx_cb(p,SLOT,seq,r);
            if(!r->locked && !r->record[0]) { pos+=2; continue; }
            r->locked=1;
            r->inverse=inv;
            r->record[1]=r->tn;
            r->record[2]=r->marker;
            r->record[3]=inv;
            count++;
        }
        if(++r->tn>4) { r->tn=1; if(++r->fn>18) r->fn=1; }
        if(++r->age>360) r->locked=0;
        pos+=SLOT;
    }
    r->size-=pos;
    memmove(r->buf,r->buf+pos,r->size);
    return count;
}

// Test vector helpers. No SDR transmission interface.
API void test_sync(uint8_t *bits,uint8_t *out) {
    uint8_t a[80]={0},m[320],c[120];
    struct conv_enc_state state;
    memcpy(a,bits,60);
    unsigned crc=~crc16_ccitt_bits(a,60);
    for(int i=0;i<16;i++) a[60+i]=(crc>>(15-i))&1;
    conv_enc_init(&state);
    conv_enc_input(&state,a,80,m);
    get_punctured_rate(TETRA_RCPC_PUNCT_2_3,m,120,c);
    block_interleave(120,11,c,out);
    tetra_scramb_bits(SCRAMB_INIT,out,120);
}
API void test_block(uint8_t *data,int n,int usage) {
    init_rm();
    if(n==30) {
        unsigned v=tetra_rm3014_compute((1<<12)|(usage<<6));
        for(int i=0;i<30;i++) data[i]=(v>>(29-i))&1;
    }
    tetra_scramb_bits(tetra_scramb_get_init(1,1,1),data,n);
}

// DMO EN 300 396-2 §§8.3, 9.4. SCH/S and SCH/H use the fixed
// line code for signalling. Only complete, CRC-valid blocks are accepted.
int rv_dm_control(int encode, int half, const uint8_t *src, uint8_t *dst) {
    const int n=half?124:60, k=half?216:120, a=half?101:11;
    uint8_t info[144]={0},mother[576],perm[216],air[216];
    if(encode){
        struct conv_enc_state state;
        memcpy(info,src,n);
        unsigned crc=~crc16_ccitt_bits(info,n);
        for(int i=0;i<16;i++)info[n+i]=(crc>>(15-i))&1;
        conv_enc_init(&state);
        conv_enc_input(&state,info,n+20,mother);
        get_punctured_rate(TETRA_RCPC_PUNCT_2_3,mother,k,perm);
        block_interleave(k,a,perm,dst);
        tetra_scramb_bits(SCRAMB_INIT,dst,k);
        return 1;
    }
    memcpy(air,src,k);
    tetra_scramb_bits(SCRAMB_INIT,air,k);
    block_deinterleave(k,a,air,perm);
    memset(mother,255,sizeof(mother));
    tetra_rcpc_depunct(TETRA_RCPC_PUNCT_2_3,perm,k,mother);
    viterbi_dec_sb1_wrapper(mother,info,n+20);
    if(crc16_ccitt_bits(info,n+16)!=0x1d0f)return 0;
    memcpy(dst,info,n);
    return 1;
}
