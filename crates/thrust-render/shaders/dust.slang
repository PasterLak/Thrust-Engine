#ifndef THRUST_DUST
#define THRUST_DUST
#include "common.slang"

static const int SPECKS = 56;

float3 floatingDust(Frame* frame, float2 uv, float aspect) {
    float2 away = (uv - frame->interior.dustCenter) * float2(aspect, 1.0);
    float glow = exp(-dot(away * float2(0.8, 1.5), away * float2(0.8, 1.5)) * 14.0) * 0.3;
    for (int i = 0; i < SPECKS; i++) {
        float4 seed = float4(hash21(float2(i, 1.7)), hash21(float2(i, 5.3)), hash21(float2(i, 9.1)), hash21(float2(i, 13.9)));
        float angle = seed.x * 6.2832 + frame->time * (seed.z - 0.5) * 0.05;
        float2 place = float2(cos(angle) * 0.62, sin(angle) * 0.36) * sqrt(seed.y);
        place += float2(sin(frame->time * 0.21 + seed.w * 40.0), cos(frame->time * 0.17 + seed.z * 40.0)) * 0.03;
        float radius = lerp(0.002, 0.026, seed.w * seed.w);
        float cover = 1.0 - smoothstep(0.75, 1.0, length(away - place) / radius);
        float shine = 0.5 + 0.5 * sin(frame->time * (0.3 + seed.x) + seed.y * 30.0);
        glow += cover * shine * lerp(0.5, 0.035, sqrt(seed.w)) * (1.0 - seed.y * 0.7);
    }
    return frame->interior.dust * glow;
}

#endif
