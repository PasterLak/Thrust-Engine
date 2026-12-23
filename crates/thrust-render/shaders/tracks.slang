#ifndef THRUST_TRACKS
#define THRUST_TRACKS
#include "common.slang"

float soleGap(float2 local) {
    float front = length((local - float2(0.055, 0.0)) / float2(0.092, 0.052));
    float heel = length((local - float2(-0.095, -0.004)) / float2(0.05, 0.038));
    return min(front, heel) - 1.0;
}

float2 besidePrint(Footprint print, float2 p) {
    float2 away = p - print.place;
    return float2(dot(away, print.heading), dot(away, float2(-print.heading.y, print.heading.x)) * print.side);
}

float soleHeight(float2 local, float2 ragged) {
    float gap = soleGap(local + ragged);
    float tread = 0.5 + 0.5 * sin(local.x * 330.0 + abs(local.y) * 120.0);
    float inside = smoothstep(0.1, -0.12, gap);
    float rim = smoothstep(0.55, 0.15, gap) * (1.0 - inside);
    return rim * 0.25 - inside * (0.72 + 0.28 * tread);
}

void applyTracks(Frame* frame, inout Surface surface, float cone) {
    if (frame->tracks == nullptr || cone > 0.03 || surface.smooth.y < 0.7 || (surface.flags & FLAG_LEAFY) != 0) return;
    Tracks* tracks = frame->tracks;
    float2 p = surface.position.xz;
    if (length(p - tracks->center) > tracks->radius) return;
    for (uint i = 0; i < tracks->count; i++) {
        Footprint print = tracks->prints[i];
        float2 away = p - print.place;
        if (dot(away, away) > 0.04 || abs(surface.position.y - print.height) > 0.25) continue;
        float2 local = besidePrint(print, p);
        float2 ragged = (float2(valueNoise(p * 90.0), valueNoise(p * 90.0 + 31.0)) - 0.5) * 0.012;
        float age = frame->time - print.time;
        float fine = saturate(1.6 - cone * 90.0);
        float height = soleHeight(local, ragged);
        float pressed = saturate(-height);
        float soft = surface.soil * smoothstep(120.0, 60.0, age);
        if (soft > 0.0) {
            const float STEP = 0.004;
            float2 rise = float2(soleHeight(local + float2(STEP, 0.0), ragged), soleHeight(local + float2(0.0, STEP), ragged)) - height;
            rise *= 0.014 / STEP * soft * fine;
            float2 slope = print.heading * rise.x + float2(-print.heading.y, print.heading.x) * (rise.y * print.side);
            surface.shading = normalize(surface.shading - float3(slope.x, 0.0, slope.y));
            surface.albedo *= lerp(1.0, 0.48, pressed * soft);
            surface.occlusion *= lerp(1.0, 0.7, pressed * soft);
        }
        float wet = sqrt(print.wet) * smoothstep(45.0, 8.0, age) * (1.0 - surface.soil * 0.6);
        float soaked = smoothstep(0.35, 0.8, pressed + (valueNoise(p * 60.0) - 0.5) * 0.5) * wet;
        surface.albedo *= lerp(1.0, 0.5, soaked);
        surface.roughness = lerp(surface.roughness, 0.28, soaked);
    }
}

float2 stepRings(Frame* frame, float2 p) {
    float2 slope = float2(0.0);
    if (frame->tracks == nullptr) return slope;
    Tracks* tracks = frame->tracks;
    for (uint i = 0; i < min(tracks->count, 5); i++) {
        float age = frame->time - tracks->prints[i].time;
        float2 away = p - tracks->prints[i].place;
        float radius = length(away);
        if (age < 0.0 || age > 2.2 || radius > 1.6) continue;
        float front = radius - 0.08 - age * 0.5;
        float packet = exp(-front * front * 190.0) * smoothstep(0.0, 0.08, age) * pow(1.0 - age / 2.2, 2.0);
        slope += away / max(radius, 1e-3) * (sin(front * 52.0) * packet * 0.32);
    }
    return slope;
}

#endif
