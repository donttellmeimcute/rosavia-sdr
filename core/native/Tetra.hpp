// SPDX-License-Identifier: AGPL-3.0-or-later
#pragma once

#include "Channels.hpp"
#include <array>
#include <algorithm>
#include <complex>
#include <cmath>
#include <vector>
#include <cstring>
using C=std::complex<float>;
constexpr float pi=3.14159265358979323846f;

struct Tetra {
    std::vector<uint8_t> state=std::vector<uint8_t>(state_size());
    C hist[1008]{},full[760]{},w[25]{},prev{},fine{};
    float rrc[129]{},phase=0,offset=0,power=0;
    int rounds=0, tick=0,burst=-1000, sync=-1000,spoken=-1000,selected=-1,good=0,voice=0,bad=0;
    struct Candidate {int ago=-1000, stolen=0;int16_t bits[274]{};};
    Candidate slots[320]{};
    Tetra(){
        w[12]=1;
        float energy=0;
        for(int i=0;i<129;i++){
            double t=(i-64)/8.,a=.35;
            rrc[i]=i==64 ? 1+a*(4/pi-1) :
                (sin(pi*t*(1-a))+4*a*t*cos(pi*t*(1+a)))/(pi*t*(1-16*a*a*t*t));
            energy+=rrc[i]*rrc[i];
        }
        for(auto& h:rrc) h/=std::sqrt(energy);
    }
    void reset(){
        rounds=0; phase=power=offset=0;prev=fine=C();
        std::fill_n(w,25,C());w[12]=1;
        std::fill_n(full,40,C());
    }
    void demod(const C* x,uint8_t* bits){
        C avg{};
        for(int i=0;i<960;i++) avg+=x[i];
        avg/=960.f;
        C osc=std::polar(1.f,-phase),step=std::polar(1.f,-2*pi*offset/48000.f);
        for(int i=0;i<960;i++){hist[48+i]=(x[i]-avg)*osc;osc*=step;}
        phase=-std::arg(osc);
        float p=0;
        for(int i=0;i<720;i++){
            const int j=144+i*4;
            C y{};
            for(int k=j%3;k<129;k+=3)y+=rrc[k]*hist[(j-k)/3];
            full[40+i]=y;p+=std::norm(y);
        }
        std::copy(hist+960,hist+1008,hist);
        p/=720;
        if(!(p>1e-18f && p<1e10f)){reset();std::memset(bits,0,720);return;}
        if(p>5*power||p<.2f*power)reset();
        power=std::max(.85f*power+.15f*p,.9f*p);
        for(int i=40;i<760;i++)full[i]/=std::sqrt(power);
        // El filtro entrega dos muestras por símbolo. Para arrancar el
        // ecualizador, elegir la fase más cercana al módulo constante.
        if(rounds==0){
            double sum[2]{}, squares[2]{};
            for(int i=80;i<760;i++){
                double q=std::norm(full[i]);
                sum[i&1]+=q;
                squares[i&1]+=q*q;
            }
            if(squares[1]*sum[0]*sum[0] < squares[0]*sum[1]*sum[1]){
                w[12]=0; w[13]=1;
            }
        }
        int peak=0;
        for(int i=1;i<25;i++)if(std::norm(w[i])>std::norm(w[peak]))peak=i;
        int shift=peak<5?8:(peak>19?-8:0);
        if(shift){
            C tmp[25]{};for(int j=0;j<25;j++)if(j+shift>=0&&j+shift<25)tmp[j+shift]=w[j];
            std::copy_n(tmp,25,w);
        }
        int n=shift==8?364:(shift==-8?356:360);
        auto dot=[&](int i){ C y{};auto a=full+16-shift+2*i;
            for(int k=0;k<25;k++)y+=a[k]*w[k];return y; };
        ++rounds;
        for(int rep=rounds==1?50:4;rep;--rep){
            C dw[25]{};
            for(int i=0;i<n;i++){
                C y=dot(i);C e=std::clamp(1.f-std::norm(y),-3.f,1.f)*y;
                for(int k=0;k<25;k++)dw[k]+=e*std::conj(full[16-shift+2*i+k]);
            }
            float energy=0;
            for(int k=0;k<25;k++){w[k]+=dw[k]*(.045f/n);energy+=std::norm(w[k]);}
            if(energy>6){std::fill_n(w,25,C());w[12]=1;break;}
        }
        C diff[364]{},v{};
        for(int i=0;i<n;i++){
            C y=dot(i);diff[i]=y*std::conj(prev);prev=y;
            C z=diff[i]/std::max(std::abs(diff[i]),1e-20f);z*=z;v-=z*z;
        }
        v/=float(n);fine=rounds==1?v:.8f*fine+.2f*v;
        float angle=std::arg(fine)/4,off=angle*18000/(2*pi);
        if(std::abs(fine)>.12f&&std::abs(off)>60)
            offset=std::clamp(offset+std::clamp(off*.08f,-65.f,65.f),-2050.f,2050.f);
        if(std::abs(fine)<.08f&&rounds>45)reset();
        C rot=std::polar(1.f,-angle);
        for(int i=0;i<n;i++){ C d=diff[i]*rot;bits[2*i]=d.imag()<0;bits[2*i+1]=d.real()<0; }
        std::copy(full+720,full+760,full);
        symbols=n;
    }
    int symbols=360;
    bool active() const {return tick-burst<18&&tick-sync<250;}
    int process(const C*x,int16_t*pcm,RadioStatus& s){
        tick++;uint8_t bits[728]{},events[16][436]{};
        symbols=360;demod(x,bits);
        int count=receive(state.data(),bits,2*symbols,*events,16),len=0;
        if(tick-spoken>19)selected=-1;
        for(int i=0;i<count;i++){
            auto e=events[i];burst=tick;
            if(e[0]==1){sync=tick;++good;}
            if(e[0]!=2&&e[0]!=3)continue;
            int key=e[1]*64+e[2];if(key>=320||(selected!=-1&&selected!=key))continue;
            int stolen=e[0]==3;int16_t parts[274]{};
            auto& c=slots[key];
            if(!canal(e+4,stolen,parts)){bad++;c.ago=-1000;continue;}
            if(selected<0){
                if(tick-c.ago>5){std::copy_n(parts,274,c.bits);c.stolen=stolen;c.ago=tick;continue;}
                selected=key;sintetizar(c.bits,c.stolen,1,pcm);len=480;voice++;
            }
            if(len+480<=1920){ sintetizar(parts,stolen,0,pcm+len);len+=480;spoken=tick;voice++; }
        }
        if(active()){
            s.protocolID=1;s.status=selected>=0?RX_VOICE:RX_SYNC;
            s.synchronizedFrames=good;s.speech=voice;s.failures=bad;s.scr=-1;
        }
        return len;
    }
};
