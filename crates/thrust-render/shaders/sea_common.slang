#ifndef THRUST_SEA
#define THRUST_SEA
#include "common.slang"

static const uint SEA_SIDE = 256;
static const uint SEA_LAYERS = 3;
static const float SEA_TILES[3] = { 93.0, 17.3, 3.1 };
static const float SEA_TURNS[3] = { 0.0, 0.62, -0.47 };
static const float SEA_SPLITS[4] = { 0.05, 4.2, 24.0, 230.0 };
static const float CHOP = 0.85;

float2 turned(float2 v, float angle) {
    float c = cos(angle);
    float s = sin(angle);
    return float2(c * v.x - s * v.y, s * v.x + c * v.y);
}

float seaSteepness(Frame* frame) {
    return 0.00035 + 0.0019 * frame->wind * frame->wind;
}

float3 seaLayerSeen(uint layer, float blurred) {
    float octaves = log2(SEA_SPLITS[layer + 1] / max(SEA_SPLITS[layer], 0.4));
    float missing = clamp(blurred - (8.0 - 1.0 - log2(SEA_SPLITS[layer + 1] * SEA_TILES[layer] / (2.0 * PI))), 0.0, octaves);
    return float3(missing, octaves, missing / octaves);
}

float2 waveSlope(Frame* frame, float2 p, float3 direction, float cone, float strength, out float lost, out float crest) {
    float2 blown = p - frame->windHeading * (frame->time * 1.7);
    float gusts = lerp(0.35, 1.35, smoothstep(0.3, 0.75, fbm(blown * float2(0.013, 0.021), 3)));
    float fall = max(-direction.y, 0.12);
    float2 lean = direction.xz / fall;
    float2 slope = float2(0.0);
    lost = 0.0;
    crest = 0.0;
    float height = 0.0;
    for (uint layer = 0; layer < SEA_LAYERS; layer++) {
        float side = SEA_TILES[layer];
        float weight = strength * (layer == 0 ? 1.0 : gusts);
        Texture2D<float4> waves = textures[NonUniformResourceIndex(frame->sea[layer])];
        float2 uv = turned(p - lean * height, SEA_TURNS[layer]) / side;
        float4 seen;
        float footprint = cone;
        if (stretched) {
            float2 along = turned(footLong.xz, SEA_TURNS[layer]) / side;
            float2 across = turned(footWide.xz, SEA_TURNS[layer]) / side;
            footprint = max(length(footWide), length(footLong) / 16.0);
            if (layer == 0) {
                for (int i = 0; i < 2; i++) {
                    height = waves.SampleGrad(samplers[frame->anisotropy], uv, along, across).z * weight;
                    uv = turned(p - lean * height, SEA_TURNS[layer]) / side;
                }
            }
            seen = waves.SampleGrad(samplers[frame->anisotropy], uv, along, across);
        } else {
            seen = waves.SampleLevel(samplers[0], uv, log2(max(footprint / side * float(SEA_SIDE), 1.0)));
        }
        slope += turned(seen.xy, -SEA_TURNS[layer]) * weight;
        crest += seen.w * weight;
        float missing = seaLayerSeen(layer, log2(max(footprint / side * float(SEA_SIDE), 1.0))).x;
        lost += seaSteepness(frame) * missing * weight * weight;
    }
    return slope;
}

#endif
