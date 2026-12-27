#ifndef THRUST_FLOW_COMMON
#define THRUST_FLOW_COMMON
#include "common.slang"

struct Between {
    uint64_t before;
    uint* field;
    uint2 panel;
    uint now;
    uint old;
    uint result;
    uint spare;
};

static const uint EMPTY = 0xffffffff;
static const uint OLD_FRAME = 0x80000000;
static const int REACH = 256;

Between* between() {
    return (Between*)(uint64_t(push.source) | (uint64_t(push.target) << 32));
}

uint packFlow(float distance, int2 offset, uint origin) {
    if (any(offset < -REACH) || any(offset >= REACH)) return EMPTY;
    uint depth = uint(saturate((log2(max(distance, 0.05)) + 5.0) / 20.0) * 8190.0);
    uint2 places = uint2(offset + REACH);
    return origin | depth << 18 | places.y << 9 | places.x;
}

int2 flowOffset(uint flow) {
    return int2(flow & 511, (flow >> 9) & 511) - REACH;
}

float2 projectNow(Frame* frame, float3 position) {
    float4 clip = transform(frame->viewProjection, position);
    if (clip.w <= 0.0) return float2(-1.0);
    return float2(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
}

float3 withPanel(Frame* frame, uint2 panel, uint2 pixel, float3 color) {
    return panel.x == 0 ? color : blendOverlay(frame, pixel, frame->overlayCorner, panel, color);
}

#endif
