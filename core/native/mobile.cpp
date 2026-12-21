// SPDX-License-Identifier: AGPL-3.0-or-later
#include "Pol.hpp"
#include <new>

struct Mobile {
    Tetra tetra;
    Pol pol;
};
extern "C" Mobile *rv_mobile_new() { return new (std::nothrow) Mobile; }
extern "C" void rv_mobile_free(Mobile *p) { delete p; }

// One block of 960 complex samples at 48 kHz, from the Rust channel filter.
// Result carries at most four 60 ms voice packets at 8 kHz.
extern "C" int rv_mobile_rx(Mobile *p, int protocol, const float *in, int16_t *pcm, RadioStatus *s) {
    *s={}; s->scr=-1;
    C iq[960];
    for (int i=0;i<960;i++) iq[i]=C(in[i*2],in[i*2+1]);
    if (protocol==1) {
        const int n=p->tetra.process(iq,pcm,*s);
        s->cause=p->tetra.selected<0 ? 0 : p->tetra.selected/64;
        return n;
    }
    return p->pol.process(iq,pcm,*s);
}