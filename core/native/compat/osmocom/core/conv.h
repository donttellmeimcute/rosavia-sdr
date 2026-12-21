// Minimal Win64 adapter for osmo-tetra's terminated K=5, rate 1/4 CCH.
#include <stdint.h>
#include <string.h>
struct osmo_conv_code {
    int N, K, len;
    const uint8_t (*next_output)[2], (*next_state)[2];
};
static int osmo_conv_decode(const struct osmo_conv_code *c, int8_t *in, uint8_t *out) {
    int score[16], next[16];
    uint8_t prev[288][16];
    if (c->len > 288 || c->len <= 0 || c->N != 4 || c->K != 5) return -1;
    for(int s=0;s<16;s++) score[s] = s ? -1000000 : 0;
    for(int i=0; i<c->len; i++, in+=4) {
        for(int s=0;s<16;s++) next[s]=-2000000;
        for(int s=0;s<16;s++) for(int b=0;b<2;b++) {
            int t=c->next_state[s][b], bits=c->next_output[s][b], val=score[s];
            for(int j=0;j<4;j++) val+=(bits & (8>>j)) ? -in[j]:in[j];
            if(val>next[t]) { next[t]=val; prev[i][t]=s; }
        }
        memcpy(score,next,sizeof score);
    }
    int state=0;
    for(int i=c->len-1;i>=0;i--) {
        out[i]=state&1;
        state=prev[i][state];
    }
    return 0;
}
