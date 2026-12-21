// Windows interface to the ETSI EN 300 395-2 reference decoder.
#include <stdint.h>
#include <string.h>
#include "source.h"
#include "channel.h"
#define API

API int canal(const uint8_t *data, int stolen, Word16 *speech) {
    Word16 soft[432], coded[432]={0}, decoded[286]={0};
    static int first=1;
    for(int i=0;i<432;i++) soft[i]=data[i] ? -127:127;
    if(stolen) Desinterleaving_Signalling(soft+216,coded+216);
    else Desinterleaving_Speech(soft,coded);
    int bad=Channel_Decoding(first,stolen,coded,decoded);
    first=0;
    if(bad) return 0;
    memcpy(speech,decoded,274*sizeof(Word16));
    return 1;
}

API void sintetizar(const Word16 *speech, int stolen, int reset, Word16 *pcm) {
    if(reset) Init_Decod_Tetra();
    for(int i=0;i<2;i++,pcm+=240) {
        Word16 serial[138]={0}, params[24];
        if(stolen && !i) { memset(pcm,0,240*sizeof(*pcm)); continue; }
        memcpy(serial+1,speech+137*i,137*sizeof(*speech));
        Bits2prm_Tetra(serial,params);
        Decod_Tetra(params,pcm);
        Post_Process(pcm,240);
    }
}
