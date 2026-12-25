#ifndef THRUST_OCCLUSION
#define THRUST_OCCLUSION
#include "clusters.slang"

#ifdef THRUST_DIRECT
float contactOcclusion(Frame* frame, uint2 pixel, float3 position, float3 normal, float distance, inout Random random) {
    static const int TAPS = 6;
    static const float2 TURN = float2(-0.737369, 0.675490);
    float radius = clamp(distance * 0.03, 0.25, 1.2);
    float reach = min(radius / distance * float(frame->size.y) * 0.8, 90.0);
    float angle = random.next() * 2.0 * PI;
    float start = random.next() + 0.2;
    float2 heading = float2(cos(angle), sin(angle)) * reach / float(TAPS);
    float2 span = 2.0 / float2(frame->size);
    float2 shift = (0.5 + frame->jitter) * span - 1.0;
    float3 right = frame->right * frame->tanX;
    float3 down = -frame->up * frame->tanY;
    float3 middle = position - frame->eye;
    float sum = 0.0;
    for (int i = 0; i < TAPS; i++) {
        int2 tap = int2(pixel) + int2(heading * (float(i) + start));
        heading = float2(heading.x * TURN.x - heading.y * TURN.y, heading.x * TURN.y + heading.y * TURN.x);
        if (any(tap < 0) || any(tap >= int2(frame->size)) || all(tap == int2(pixel))) continue;
        float stored = textures[frame->drawnDepth].Load(int3(tap, 0)).r;
        if (stored <= 0.0) continue;
        float2 ndc = float2(tap) * span + shift;
        float3 away = (frame->forward + right * ndc.x + down * ndc.y) * (NEAR_PLANE / stored) - middle;
        float inverse = rsqrt(max(dot(away, away), 1e-8));
        sum += saturate(dot(normal, away) * inverse - 0.12) * saturate(1.0 - 1.0 / (inverse * radius));
    }
    return saturate(1.0 - sum * 2.6 / float(TAPS));
}
#else
float contactOcclusion(Frame* frame, uint2 pixel, float3 position, float3 normal, float distance, inout Random random) {
    static const int TAPS = 6;
    float radius = clamp(distance * 0.03, 0.25, 1.2);
    float reach = min(radius / distance * float(frame->size.y) * 0.8, 90.0);
    float angle = random.next() * 2.0 * PI;
    float start = random.next();
    float sum = 0.0;
    for (int i = 0; i < TAPS; i++) {
        float turn = angle + float(i) * 2.39996;
        float2 offset = float2(cos(turn), sin(turn)) * reach * (float(i) + start + 0.2) / float(TAPS);
        int2 tap = int2(pixel) + int2(offset);
        if (any(tap < 0) || any(tap >= int2(frame->size)) || all(tap == int2(pixel))) continue;
        float depth = images[frame->depth][uint2(tap)].r;
        if (depth >= FAR) continue;
        float3 away = worldPosition(frame, uint2(tap), depth) - position;
        float size = length(away);
        sum += saturate(dot(normal, away) / max(size, 1e-4) - 0.12) * saturate(1.0 - size / radius);
    }
    return saturate(1.0 - sum * 2.6 / float(TAPS));
}
#endif

#endif
