#ifndef THRUST_SAMPLING
#define THRUST_SAMPLING
#include "common.slang"
#include "pages.slang"
#include "quiet.slang"

static uint notedSlot = 0;
static uint notedLevel = 0;
static uint heardNotes = 0;
static uint noteLot = 1;
static bool stretched = false;
static const uint FOURFOLD = 3;
static float3 footLong;
static float3 footWide;

bool noteLevel(uint slot, float level) {
    if (QUIET) return false;
    heardNotes += 1;
    noteLot = noteLot * 1664525u + 1013904223u;
    bool taken = (noteLot >> 16) * heardNotes < 65536u;
    notedSlot = taken ? slot : notedSlot;
    notedLevel = taken ? uint(clamp(level * 8.0 + 128.0, 0.0, 4095.0)) : notedLevel;
    return taken;
}

void startNotes(Frame* frame, uint2 pixel) {
    heardNotes = 0;
    notedWish = 1e9;
    noteLot = (pixel.x * 73856093u) ^ (pixel.y * 19349663u) ^ (frame->index * 83492791u);
}

void sendNote(Frame* frame, uint2 pixel) {
    if (QUIET) return;
    uint2 turn = pixel + uint2(frame->index, frame->index >> 1);
    if ((FINISHES & FINISH_PAGED) != 0 && frame->pages != nullptr && ((turn.x | turn.y) & 1) == 0) sendPage(frame, pixel);
    if (heardNotes > 0 && ((turn.x | turn.y) & 1) == 0) InterlockedMin(frame->feedback[notedSlot], notedLevel);
}

float4 sampleMap(uint entry, float2 uv, float lod) {
    uint slot = entry & 0x7fff;
    float level = lod - float(int(entry) >> 16);
    bool noted = noteLevel(slot, level);
    if ((FINISHES & FINISH_PAGED) != 0 && (entry & PAGED) != 0) level = pagedLevel(slot, uv, level, 1.0, noteLot >> 8, noted);
    return textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], uv, level);
}

float4 sampleStretched(uint entry, float2 uv, float2 along, float2 across) {
    Frame* frame = push.frame;
    uint slot = entry & 0x7fff;
    float shorter = max(length(across), length(along) / float(1u << (frame->anisotropy - 1)));
    float level = log2(max(shorter, 1e-7)) + 10.0 - float(int(entry) >> 16);
    bool noted = noteLevel(slot, level);
    if ((FINISHES & FINISH_PAGED) != 0 && (entry & PAGED) != 0) {
        float aspect = length(along) / max(shorter, 1e-7);
        float wider = exp2(max(pagedLevel(slot, uv, level, aspect, noteLot >> 8, noted), 0.0) - max(level, 0.0));
        along *= wider;
        across *= wider;
    }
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
    if (entry == NO_TEXTURE) return float4(1.0);
    if (!stretched) return sampleMap(entry, uv, lod);
    return sampleStretched(entry, uv, planar(footLong, axis) / meters, planar(footWide, axis) / meters);
}

#endif
