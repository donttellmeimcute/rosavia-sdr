// SPDX-License-Identifier: AGPL-3.0-or-later
#pragma once
#include "Tetra.hpp"
#include <deque>
#include <numeric>
struct Pol {
    using Block=std::array<float,960>;
    using Phase=std::array<C,960>;
    std::deque<Block> window;
    std::deque<Phase> groups;
    Phase group{};
    C z[3][2]{},prev{};
    int t=0,pos=-1,sign=1,scr=-1,miss=0,good=0,data=0,voice=0,code=RX_SYNC,cause=-1;
    int mode=0,lastHeader=-1000,lastData=-1000;
    float center=0;
    bool pending=false,reset=true;
    uint8_t rows[128][124]{},prior[120]{};
    std::vector<uint8_t> parts;
    int lastFn=-1;
    void stopVoice(){pending=false;reset=true;}
    void packet(const uint8_t* p,size_t size){
        data++;lastData=t;code=RX_DATA;cause=-1;
        if((p[2]&0xef)!=3||p[3]&0xc0)return;
        size_t n=size==8?2:p[4];
        if(n==0||(size>8&&n>size-7))return;
        auto body=p+(size==8?4:5);
        int op=body[0],key=-1;
        if(op==0x58||op==0x57||op==0xe2||op==0x35||op==0x55||op==0x32||op==0x3e||op==0x34){
            mode=0;stopVoice();
        }
        if(op==0x58&&n>=2){code=RX_IDLE;cause=body[1];}
        if(pos<0)return;
        if(op==0x3e&&n==3&&body[1]==0x83)key=body[2];
        if(op==0x34&&n>=15&&body[5]==scr)key=body[6];
        if(key>=0){mode=(key&15)?2:1;lastHeader=t;}
    }
    void pushData(const uint8_t* row){
        int fn=row[3];auto p=row+4;
        if(fn==0){
            parts.clear();
            if(pol_fcs(p,8))packet(p,8);else mode=0;
        }else if(fn==1){
            if(parts.size()>=24&&lastFn==2&&pol_fcs(parts.data(),int(parts.size()))){
                packet(parts.data(),parts.size());parts.clear();
            }else parts.assign(p,p+8);
        }else if(parts.size()==8&&fn==3){
            parts.insert(parts.end(),p,p+8);
            if(pol_fcs(parts.data(),16))packet(parts.data(),16);else mode=0;
            parts.clear();
        }else if(parts.size()==8||parts.size()==16||(lastFn==3&&!parts.empty()&&parts.size()<72)){
            parts.insert(parts.end(),p,p+8);
        }else{parts.clear();mode=0;}
        lastFn=fn;
    }
    int decode(const float* f,int known){
        int sync=0;uint8_t bits[152];
        for(int i=1;i<8;i++)sync=2*sync+(f[i]>0);
        if(__builtin_popcount(unsigned(sync^0x53))>1)return 0;
        for(int i=0;i<152;i++)bits[i]=f[8+i]>0;
        return pol_decode(bits,known,*rows);
    }
    bool single(const uint8_t* r){
        return r[0]==2&&r[3]==0&&pol_fcs(r+4,8);
    }
    int accept(const float* f,int16_t* pcm){
        auto r=rows[0];
        if(decode(f,scr)!=1||(r[0]==1&&r[2]>3)){
            miss++;if(!parts.empty())mode=0;parts.clear();stopVoice();return 0;
        }
        good++;miss=0;
        if(r[0]==2){stopVoice();pushData(r);return 0;}
        if(!parts.empty()){mode=0;parts.clear();}
        if(mode!=1){code=mode==2?RX_PROTECTED:RX_UNCONFIRMED;return 0;}
        lastHeader=t;
        if(reset&&!pending){std::copy_n(r+4,120,prior);pending=true;return 0;}
        int n=0;
        if(pending){
            if(pol_pcm(prior,1,pcm)){voice++;n=160;}
            pending=false;
        }
        reset=!pol_pcm(r+4,0,pcm+n);
        if(!reset){voice++;n+=160;code=RX_VOICE;}
        return n;
    }
    float sample(int at) const {return window[at/960][at%960];}
    void frame(float* y,int start,int polarity,int block){
        for(int j=0;j<160;j++)y[j]=polarity*(sample(block*960+start+6*j)-center);
    }
    void acquire(){
        std::array<float,7680> all;
        for(int i=0;i<7680;i++)all[i]=sample(i);
        std::nth_element(all.begin(),all.begin()+768,all.end());float low=all[768];
        std::nth_element(all.begin(),all.begin()+6912,all.end());center=.5f*(low+all[6912]);
        float eye[6]{};
        for(int i=0;i<7680;i++)eye[i%6]+=std::abs(sample(i)-center)/1280;
        for(int test=0;test<3;test++){
            int ph=int(std::max_element(eye,eye+6)-eye);
            if(eye[ph]<.065f||eye[ph]>.31f)return;
            eye[ph]=0;
            for(int s=ph;s<960;s+=6){
                int plus=0,minus=0;
                for(int b=0;b<7;b++){
                    int word=0;
                    for(int i=1;i<8;i++)word=word*2+(sample(960*b+s+6*i)>center);
                    plus+=word==0x53;minus+=word==0x2c;
                }
                if(std::max(plus,minus)<5)continue;
                int votes[128]{},polarity=plus>minus?1:-1;
                for(int b=0;b<7;b++){
                    float y[160];frame(y,s,polarity,b);
                    int n=decode(y,-1);
                    for(int i=0;i<n;i++){
                        auto r=rows[i];
                        votes[r[1]]+=single(r)?3:(r[2]<=(r[0]==2?2:1));
                        if(votes[r[1]]>=3){
                            pos=s;sign=polarity;scr=r[1];mode=0;stopVoice();return;
                        }
                    }
                }
            }
        }
    }
    void combine(){
        if(groups.size()<2)return;
        Phase acc{};
        for(auto& w:groups)for(int i=0;i<960;i++)acc[i]+=w[i];
        C rotation=std::polar(1.f,-std::arg(std::accumulate(acc.begin(),acc.end(),C{})));
        float y[960]{},eye[6]{};
        for(int i=0;i<960;i++){y[i]=(rotation*acc[i]).imag();eye[i%6]+=std::abs(y[i]);}
        for(int test=0;test<3;test++){
            int ph=int(std::max_element(eye,eye+6)-eye);
            if(eye[ph]<1e-7)return;
            eye[ph]=0;
            for(int s=ph;s<960;s+=6){
                int word=0;
                for(int j=1;j<8;j++)word=word*2+(y[(s+6*j)%960]>0);
                if(word!=0x53&&word!=0x2c)continue;
                float f[160];for(int j=0;j<160;j++)f[j]=(word==0x53?1:-1)*y[(s+6*j)%960];
                int n=decode(f,-1);
                for(int i=0;i<n;i++)if(single(rows[i])){
                    scr=rows[i][1];good++;packet(rows[i]+4,8);return;
                }
            }
        }
    }
    int process(const C* x,int16_t *pcm,RadioStatus& status){
        ++t;int len=0;
        const float a[3][2]={{1.13330641f,.32917315f},{1.24521891f,.46042723f},{1.50214182f,.76175353f}};
        Phase phase{};float power=0; Block fm{},smooth{};
        for(int i=0;i<960;i++){
            C v=x[i]*.00017098737f;
            for(int j=0;j<3;j++){
                C u=v+z[j][0];z[j][0]=2.f*v+a[j][0]*u+z[j][1];z[j][1]=v-a[j][1]*u;v=u;
            }
            phase[i]=v*std::conj(prev);prev=v;
            fm[i]=std::arg(phase[i]);power+=std::abs(phase[i]);
        }
        for(int i=0;i<960;i++)smooth[i]=.5f*fm[i]+.25f*((i?fm[i-1]:0)+(i<959?fm[i+1]:0));
        if(window.size()==8)window.pop_front();
        window.push_back(smooth);
        if(pos<0){
            for(int i=0;i<960;i++)group[i]+=phase[i]*(960/std::max(power,1e-18f));
            if(t%16==0){if(groups.size()>=16)groups.pop_front();groups.push_back(group);group.fill({});}
            if(window.size()==8&&t%4==0)acquire();
            if(pos>=0){
                for(int b=0;b<6;b++){float y[160];frame(y,pos,sign,b);len+=accept(y,pcm+len);}
            }else if(t%16==0){
                combine();if(t-lastData>48)scr=-1;
            }
        }else{
            if(t-lastHeader>15){mode=0;stopVoice();}
            if(t%8==0){
                float eye[6]{};
                for(int j=0;j<7680;j++)eye[j%6]+=std::abs(sample(j)-center);
                int ph=int(std::max_element(eye,eye+6)-eye);
                int drift=(ph-pos+9603)%6-3;pos+=(drift>0)-(drift<0);
            }
            if(pos<0||pos>=1920){*this=Pol();return 0;}
            float y[160];frame(y,pos,sign,5);len=accept(y,pcm);
            if(miss>=6){*this=Pol();return 0;}
        }
        if(scr>=0){
            status.protocolID=2;status.scr=scr;status.synchronizedFrames=good;status.packets=data;
            status.speech=voice;status.status=code;status.cause=cause;
        }
        return len;
    }
};
