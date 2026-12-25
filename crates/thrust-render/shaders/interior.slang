#ifndef THRUST_INTERIOR
#define THRUST_INTERIOR
#include "common.slang"

static const float FINEST = INTERIOR ? -4.0 : 0.0;
static bool seekingPane = false;
#ifdef THRUST_ROOM_LIGHT
static const bool PRECISE = false;
#else
static const bool PRECISE = true;
#endif

bool isRich(Frame* frame) {
    return INTERIOR && (frame->features & USE_DIRECT) == 0;
}

bool isBeam(Frame* frame, uint lamp) {
    return INTERIOR && lamp + 1 == frame->interior.beam;
}

float3 throughCloth(float3 position, float3 toward) {
    return position + toward * 0.03;
}

float3 torchPattern(float2 uv) {
    float2 p = uv - 0.5;
    float radius = length(p) * 2.0;
    float turn = atan2(p.y, p.x);
    float wobble = radius + 0.02 * sin(turn * 3.0 + 1.0) + 0.012 * sin(turn * 7.0);
    float core = 0.75 * exp(-wobble * wobble * 16.0);
    float rings = 0.13 * cos(wobble * 30.0) * smoothstep(0.1, 0.25, wobble) * smoothstep(0.95, 0.5, wobble);
    float rim = 0.3 * exp(-(wobble - 0.72) * (wobble - 0.72) * 260.0);
    float smudge = 0.86 + 0.28 * valueNoise(uv * 6.0 + 3.0);
    return (0.8 + core + rings + rim) * smudge * lerp(float3(1.06, 1.0, 0.9), float3(0.93, 0.98, 1.08), smoothstep(0.15, 0.8, radius));
}

float flameHeat(Frame* frame, float2 uv) {
    float seed = floor(uv.x) * 7.7;
    float2 p = float2(uv.x - floor(uv.x) - 0.5, 1.0 - uv.y);
    float time = frame->time * 1.9 + seed;
    p.x += (valueNoise(float2(seed, p.y * 2.2 - time)) - 0.5) * 0.36 * p.y;
    float lick = valueNoise(float2(p.x * 7.0 + seed, p.y * 3.0 - time * 1.7)) * 0.6 + valueNoise(float2(p.x * 17.0, p.y * 7.0 - time * 2.9)) * 0.4;
    float width = 0.36 * sqrt(saturate(p.y * 7.0)) * (1.0 - 0.75 * p.y);
    float body = saturate(1.0 - abs(p.x) / max(width, 1e-3));
    return saturate(body * 1.5 - p.y * 0.55 - (1.0 - lick) * (0.35 + 0.75 * p.y));
}

float3 flameColor(float heat) {
    return lerp(float3(1.0, 0.16, 0.015), float3(1.0, 0.72, 0.28), smoothstep(0.05, 0.75, heat));
}

bool passesRoom(Frame* frame, Material material, float2 uv, float3 direction, out bool passes) {
    bool pane = finished(material.finish, FINISH_PANE);
    passes = seekingPane && pane;
    if (seekingPane || pane) return true;
    if (!finished(material.finish, FINISH_FLAME)) return false;
    if (!PRECISE) {
        passes = abs(frac(uv.x) - 0.5) < 0.2 * uv.y;
        return true;
    }
    passes = flameHeat(frame, uv) * 1.6 > hash31(direction * 1511.0 + float(frame->index % 61) * 7.31);
    return true;
}

#endif
