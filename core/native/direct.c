// Adaptador del codificador ETSI EN 300 395-2 para dos tramas de 30 ms.
#include <stdint.h>
#include <string.h>
#include "source.h"
#include "channel.h"

extern Word16 *new_speech;

void rv_tch_encode(int reset, const int16_t *audio, uint8_t *out) {
    Word16 speech[274], coded[432], air[432];
    if (reset) {
        Init_Pre_Process();
        Init_Coder_Tetra();
    }
    for (int i=0; i<2; ++i) {
        Word16 params[24]={0}, synth[240], serial[138]={0};
        memcpy(new_speech, audio+240*i, 240*sizeof(Word16));
        Pre_Process(new_speech,240);
        Coder_Tetra(params,synth);
        Prm2bits_Tetra(params,serial);
        memcpy(speech+137*i, serial+1, 137*sizeof(Word16));
    }
    Channel_Encoding(reset,0,speech,coded);
    Interleaving_Speech(coded,air);
    for (int i=0;i<432;i++) out[i]=air[i]<0;
}
