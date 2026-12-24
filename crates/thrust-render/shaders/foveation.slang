#ifndef THRUST_FOVEATION
#define THRUST_FOVEATION
#include "common.slang"

bool isCoarse(Frame* frame, uint2 pixel) {
    if (frame->fovea == 0.0) return false;
    float2 middle = float2(pixel & ~1u) + 1.0;
    float2 away = (middle / float2(frame->size) - frame->ahead) * 2.0 * float2(frame->tanX, frame->tanY);
    return dot(away, away) > frame->fovea * frame->fovea;
}

bool isLit(Frame* frame, uint2 pixel) {
    return all(pixel < frame->size) && images[frame->depth][pixel].r < FAR;
}

uint2 litPixel(Frame* frame, uint2 pixel) {
    uint2 corner = pixel & ~1u;
    for (uint i = 0; i < 4; i++) {
        uint turn = (frame->index + i) & 3;
        uint2 chosen = corner + uint2((turn ^ (turn >> 1)) & 1, turn >> 1);
        if (isLit(frame, chosen)) return chosen;
    }
    return pixel;
}

bool takePixel(Frame* frame, inout uint2 pixel) {
    bool coarse = push.stepSize == 2;
    if (coarse) pixel *= 2;
    if (any(pixel >= frame->size) || isCoarse(frame, pixel) != coarse) return false;
    if (coarse) pixel = litPixel(frame, pixel);
    return true;
}

void keepLight(Frame* frame, uint2 pixel, float4 light) {
    if (push.stepSize != 2) {
        images[frame->light][pixel] = light;
        return;
    }
    uint2 corner = pixel & ~1u;
    for (uint i = 0; i < 4; i++) {
        uint2 place = corner + uint2(i & 1, i >> 1);
        if (all(place < frame->size)) images[frame->light][place] = isLit(frame, place) ? light : float4(0.0);
    }
}

#endif
