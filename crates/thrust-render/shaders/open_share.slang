#ifndef THRUST_OPEN_SHARE
#define THRUST_OPEN_SHARE
#include "common.slang"

float openShare(Frame* frame, float2 uv, float distance) {
    float2 place = uv * float2(frame->size) - frame->jitter - 0.5;
    int2 first = int2(floor(place));
    float2 share = place - float2(first);
    float open = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 offset = int2(i & 1, i >> 1);
        int2 pixel = clamp(first + offset, int2(0), int2(frame->size) - 1);
        float2 part = lerp(1.0 - share, share, float2(offset));
        open += textures[frame->depth][pixel].r * 1.004 + 0.006 > distance ? part.x * part.y : 0.0;
    }
    return open;
}

#endif
