#ifndef THRUST_SAMPLING
#define THRUST_SAMPLING
#include "common.slang"
#include "quiet.slang"

static uint notedSlot = 0;
static uint notedLevel = 0;
static uint heardNotes = 0;
static uint noteLot = 1;
static bool stretched = false;
static const uint FOURFOLD = 3;
static float3 footLong;
static float3 footWide;

void noteLevel(uint slot, float level) {
    if (QUIET) return;
    heardNotes += 1;
    noteLot = noteLot * 1664525u + 1013904223u;
    bool taken = (noteLot >> 16) * heardNotes < 65536u;
    notedSlot = taken ? slot : notedSlot;
    notedLevel = taken ? uint(clamp(level * 8.0 + 128.0, 0.0, 4095.0)) : notedLevel;
}

void startNotes(Frame* frame, uint2 pixel) {
    heardNotes = 0;
    noteLot = (pixel.x * 73856093u) ^ (pixel.y * 19349663u) ^ (frame->index * 83492791u);
}

void sendNote(Frame* frame, uint2 pixel) {
    uint2 turn = pixel + uint2(frame->index, frame->index >> 1);
    if (!QUIET && heardNotes > 0 && ((turn.x | turn.y) & 1) == 0) InterlockedMin(frame->feedback[notedSlot], notedLevel);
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
