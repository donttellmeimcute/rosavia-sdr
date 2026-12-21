#pragma once
#include <cstdint>
extern "C" {
int state_size();
int receive(void*, const uint8_t*, int, uint8_t*, int);
int canal(const uint8_t*,int,int16_t*);
void sintetizar(const int16_t*,int,int,int16_t*);
int pol_decode(const uint8_t*,int,uint8_t*);
int pol_fcs(const uint8_t*,int);
int pol_pcm(const uint8_t*,int,int16_t*);
}

typedef struct {
    int32_t protocolID, scr, synchronizedFrames, packets, speech, failures;
    int32_t status, cause;
    float level;
} RadioStatus;
enum { RX_SEARCH, RX_SYNC, RX_VOICE, RX_IDLE, RX_PROTECTED, RX_UNCONFIRMED, RX_DATA };
