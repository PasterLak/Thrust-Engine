#ifndef THRUST_SAMPLING
#define THRUST_SAMPLING
#include "common.slang"

static bool noting = false;
static bool stretched = false;
static const uint FOURFOLD = 3;
static float3 footLong;
static float3 footWide;

void noteLevel(uint slot, float level) {
    if (noting) InterlockedMin(push.frame->feedback[slot], uint(clamp(level * 8.0 + 128.0, 0.0, 4095.0)));
}

float4 sampleMap(uint entry, float2 uv, float lod) {
    uint slot = entry & 0xffff;
    float level = lod - float(int(entry) >> 16);
    noteLevel(slot, level);
    return textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], uv, level);
}

float4 sampleStretched(uint entry, float2 uv, float2 along, float2 across) {
    Frame* frame = push.frame;
    uint slot = entry & 0xffff;
    float shorter = max(length(across), length(along) / float(1u << (frame->anisotropy - 1)));
    noteLevel(slot, log2(max(shorter, 1e-7)) + 10.0 - float(int(entry) >> 16));
    return textures[NonUniformResourceIndex(slot)].SampleGrad(samplers[frame->anisotropy], uv, along, across);
}

void setFootprint(Frame* frame, float3 direction, float3 normal, float cone, bool detailed) {
    float facing = abs(dot(direction, normal));
    stretched = detailed && frame->anisotropy != 0 && facing < (frame->anisotropy > FOURFOLD ? 0.8 : 0.5);
    if (!stretched) return;
    footWide = normalize(cross(direction, normal)) * cone;
    footLong = normalize(direction - normal * dot(direction, normal)) * cone / max(facing, 0.03);
}

float2 planar(float3 v, int axis) {
    return axis == 0 ? v.zy : axis == 1 ? v.xz : v.xy;
}

float4 samplePlanar(uint entry, float2 uv, float meters, float lod, int axis) {
    if (!stretched) return sampleMap(entry, uv, lod);
    return sampleStretched(entry, uv, planar(footLong, axis) / meters, planar(footWide, axis) / meters);
}

#endif
