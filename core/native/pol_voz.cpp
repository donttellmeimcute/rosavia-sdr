// SPDX-License-Identifier: GPL-3.0-or-later
// Windows adapter for tetrapol-rpcelp. The CLI is excluded at build time.
#include "rpcelp_body.inc"
#include <stdint.h>
extern "C"  int pol_pcm(const uint8_t *bits,int reset,int16_t *pcm) {
    static bool startup=(init(),true);
    static rpcelp_decode_t decoder;
    if(reset) decoder.clear();
    vector<bool> input(120);
    for(int i=0;i<120;i++) input[i]=bits[i]!=0;
    const double *r=decoder.decode(input);
    double peak=0.;
    for(int i=0;i<160;i++) {
        if(!isfinite(r[i]) || fabs(r[i])>2.) {
            decoder.clear();
            memset(pcm,0,160*sizeof(*pcm));
            return 0;
        }
        peak=fmax(peak,fabs(r[i]));
    }
    // Avoid integer wrap and cap the amplitude of damaged or loud frames.
    double volume=fmin(250000.,15500./(peak+1.e-12));
    for(int i=0;i<160;i++) pcm[i]=(int16_t)(r[i]*volume);
    return 1;
}
