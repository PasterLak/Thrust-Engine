#ifndef THRUST_SHARPEN
#define THRUST_SHARPEN
#include "common.slang"

float peak(float3 color) {
    return max(color.r, max(color.g, color.b));
}

float3 compress(float3 color, float exposure) {
    color *= exposure;
    return color / (1.0 + peak(color));
}

float3 sharpenContrast(Frame* frame, float3 middle, float3 ring[4]) {
    const float LIMIT = 0.1875;
    float exposure = frame->exposure[0];
    float3 center = compress(middle, exposure);
    float3 low = float3(1.0);
    float3 high = float3(0.0);
    float3 sum = float3(0.0);
    for (int i = 0; i < 4; i++) {
        float3 tap = compress(ring[i], exposure);
        low = min(low, tap);
        high = max(high, tap);
        sum += tap;
    }
    float light = luminance(center);
    float noise = abs(luminance(sum) * 0.25 - light);
    float span = max(luminance(high), light) - min(luminance(low), light);
    float keep = 1.0 - 0.5 * saturate(noise / max(span, 1e-5));
    float3 floorLobe = min(low, center) / max(4.0 * high, 1e-5);
    float3 ceilingLobe = (1.0 - max(high, center)) / min(4.0 * low - 4.0, -1e-5);
    float lobe = clamp(peak(max(-floorLobe, ceilingLobe)), -LIMIT, 0.0) * frame->sharpness * keep;
    float3 result = saturate((sum * lobe + center) / (4.0 * lobe + 1.0));
    return result / max(1.0 - peak(result), 1e-3) / max(exposure, 1e-6);
}

#endif
