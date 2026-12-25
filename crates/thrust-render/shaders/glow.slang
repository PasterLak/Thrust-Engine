#ifndef THRUST_GLOW
#define THRUST_GLOW
#include "common.slang"

static const float GLOW_LEVEL = 2.0;

float2 levelSize(Frame* frame, float level) {
    return max(floor(float2(frame->outputSize) / exp2(level)), 1.0);
}

float2 glowSize(Frame* frame) {
    return levelSize(frame, GLOW_LEVEL);
}

float3 smoothTexture(uint slot, float2 uv, float2 size, float level) {
    float2 extent;
    float levels;
    textures[slot].GetDimensions(uint(level), extent.x, extent.y, levels);
    float2 place = uv * size - 0.5;
    float2 share = fract(place);
    float2 rest = 1.0 - share;
    float2 cube = share * share * share;
    float2 early = rest * rest * rest / 6.0;
    float2 low = early + (4.0 - 6.0 * share * share + 3.0 * cube) / 6.0;
    float2 high = 1.0 - low;
    float2 first = floor(place) + 0.5;
    float2 near = clamp(first - early / low, 0.5, size - 0.5) / extent;
    float2 far = clamp(first + 1.0 + cube / (6.0 * high), 0.5, size - 0.5) / extent;
    float3 sum = float3(0.0);
    for (int i = 0; i < 4; i++) {
        bool2 later = bool2((i & 1) != 0, (i >> 1) != 0);
        float2 weight = select(later, high, low);
        sum += textures[slot].SampleLevel(samplers[1], select(later, far, near), level).rgb * weight.x * weight.y;
    }
    return sum;
}

#endif
