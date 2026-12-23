#ifndef THRUST_LENS
#define THRUST_LENS
#include "common.slang"

static const uint LENS_TILE = 16;
static const float WIDEST_BLUR = 0.02;
static const float LENS_POWER = 2.5;

float blurRadius(Frame* frame, float distance) {
    if (frame->aperture <= 0.0) return 0.0;
    float focused = frame->focus > 0.0 ? 1.0 / frame->focus : frame->exposure[1];
    return frame->aperture * WIDEST_BLUR * min(LENS_POWER * abs(1.0 / max(distance, 0.05) - focused), 1.0);
}

#endif
