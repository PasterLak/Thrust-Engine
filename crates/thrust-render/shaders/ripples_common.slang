#ifndef THRUST_RIPPLES
#define THRUST_RIPPLES
#include "common.slang"

static const uint RIPPLE_SIDE = 512;
static const float RIPPLE_CELL = 0.1;
static const uint NO_RIPPLES = 0xffffffff;

float2 rippleUv(Frame* frame, float2 p) {
    return (p - frame->rippleCenter) / (RIPPLE_CELL * float(RIPPLE_SIDE)) + 0.5;
}

float2 rippleSlope(Frame* frame, float2 p, float cone, out float foam) {
    foam = 0.0;
    if (frame->ripples[0] == NO_RIPPLES || cone > 3.0) return float2(0.0);
    float2 uv = rippleUv(frame, p);
    if (any(uv <= 0.01) || any(uv >= 0.99)) return float2(0.0);
    Texture2D<float4> water = textures[frame->ripples[0]];
    float wide = max(1.0, cone * 0.7 / RIPPLE_CELL);
    float APART = wide / float(RIPPLE_SIDE);
    float right = water.SampleLevel(samplers[1], uv + float2(APART, 0.0), 0.0).r;
    float left = water.SampleLevel(samplers[1], uv - float2(APART, 0.0), 0.0).r;
    float up = water.SampleLevel(samplers[1], uv + float2(0.0, APART), 0.0).r;
    float down = water.SampleLevel(samplers[1], uv - float2(0.0, APART), 0.0).r;
    foam = water.SampleLevel(samplers[1], uv, 0.0).b;
    return float2(right - left, up - down) * (smoothstep(3.0, 1.0, cone) / (2.0 * RIPPLE_CELL * wide));
}

#endif
