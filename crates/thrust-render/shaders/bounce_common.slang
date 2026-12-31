#ifndef THRUST_BOUNCE_COMMON
#define THRUST_BOUNCE_COMMON
#include "clusters.slang"

static const int BOUNCE_STEP = 2;

bool drawnPlace(Frame* frame, int2 pixel, out float3 fromEye, out float depth) {
    fromEye = float3(0.0);
    depth = 0.0;
    if (any(pixel < 0) || any(pixel >= int2(frame->size))) return false;
    float stored = textures[frame->drawnDepth].Load(int3(pixel, 0)).r;
    if (stored <= 0.0) return false;
    float2 ndc = (float2(pixel) + 0.5 + frame->jitter) * 2.0 / float2(frame->size) - 1.0;
    depth = NEAR_PLANE / stored;
    fromEye = (frame->axis + frame->right * (frame->tanX * ndc.x) - frame->up * (frame->tanY * ndc.y)) * depth;
    return true;
}

float4 bouncedLight(Frame* frame, uint2 pixel, float3 normal, float3 fromEye) {
    float depth = max(dot(fromEye, frame->forward), 1e-3);
    float slack = 1.0 / (0.02 * depth + 0.02);
    int2 last = int2((frame->size + 1) / BOUNCE_STEP) - 1;
    int2 middle = int2(pixel) / BOUNCE_STEP;
    float4 sum = float4(0.0, 0.0, 0.0, 1.0) * 1e-4;
    float total = 1e-4;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 cell = clamp(middle + int2(x, y), int2(0), last);
            float there = images[frame->moments][cell].y;
            if (there <= 0.0) continue;
            float2 ndc = (float2(cell * BOUNCE_STEP) + 0.5 + frame->jitter) * 2.0 / float2(frame->size) - 1.0;
            float3 place = (frame->axis + frame->right * (frame->tanX * ndc.x) - frame->up * (frame->tanY * ndc.y)) * there;
            float2 apart = float2(cell * BOUNCE_STEP) - float2(pixel);
            float weight = exp(-0.12 * dot(apart, apart) - abs(dot(normal, place - fromEye)) * slack);
            sum += images[frame->nextLightHistory][cell] * weight;
            total += weight;
        }
    }
    return sum / total;
}

#endif
