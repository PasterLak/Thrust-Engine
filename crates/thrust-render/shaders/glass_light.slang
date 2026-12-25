#ifndef THRUST_GLASS_LIGHT
#define THRUST_GLASS_LIGHT
#include "glass_common.slang"

static const uint MASK_GLASS = 32;
static const float GLASS_REACH = 7.0;
static const float GATHERED_ANGLE = 0.32;
static const float FOCUS_ANGLE = 0.11;
static const int GLASS_CROSSINGS = 6;
static const int GLASS_SAMPLES = 3;

float3 followGlass(Frame* frame, Hit hit, float3 origin, float3 direction, inout Random random, out float3 left) {
    float3 kept = float3(1.0);
    float3 start = origin;
    for (int i = 0; i < GLASS_CROSSINGS && hit.valid; i++) {
        Crossing crossing = crossingAt(frame, hit, start, direction);
        float lost = glassMirror(crossing, direction, crossing.shading);
        if (lost >= 1.0) {
            direction = mirrorAt(crossing, direction, crossing.shading, start);
        } else {
            direction = passAt(crossing, direction, crossing.shading, start);
            kept *= crossing.tint * (1.0 - lost);
        }
        hit = traceClosest(frame, start, direction, GLASS_REACH, MASK_GLASS, 0.0);
    }
    left = direction;
    if (hit.valid || max(kept.r, max(kept.g, kept.b)) < 0.01) return float3(0.0);
    float aligned = dot(direction, frame->lightDirection);
    if (aligned < cos(FOCUS_ANGLE)) return float3(0.0);
    return kept * sunVisibility(frame, start, direction, 900.0, random);
}

float3 sunThroughGlass(Frame* frame, float3 position, float3 origin, float3 shading, inout Random random, inout float visible) {
    float3 key = frame->lightDirection;
    float3 sum = float3(0.0);
    float3 left;
    Hit hit = traceClosest(frame, origin, key, GLASS_REACH, MASK_GLASS, 0.0);
    if (hit.valid) {
        if (visible > 0.0 && crossingAt(frame, hit, origin, key).thin) {
            sum = followGlass(frame, hit, origin, key, random, left) * (visible * saturate(dot(shading, key)));
        }
        visible = 0.0;
    }
    float gain = (GATHERED_ANGLE * GATHERED_ANGLE) / (FOCUS_ANGLE * FOCUS_ANGLE * float(GLASS_SAMPLES));
    float clouds = -1.0;
    for (int i = 0; i < GLASS_SAMPLES; i++) {
        float3 toward = coneDirection(key, GATHERED_ANGLE, random.next2());
        float facing = dot(shading, toward);
        if (facing <= 0.0) continue;
        Hit lens = traceClosest(frame, origin, toward, GLASS_REACH, MASK_GLASS, 0.0);
        if (!lens.valid || crossingAt(frame, lens, origin, toward).thin) continue;
        float3 light = followGlass(frame, lens, origin, toward, random, left);
        if (light.g + light.r + light.b <= 0.0) continue;
        if (clouds < 0.0) clouds = cloudShadow(frame, position);
        sum += light * (facing * gain * clouds);
    }
    return sum * frame->lightColor;
}

#endif
