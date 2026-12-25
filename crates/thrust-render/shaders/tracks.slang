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
    if (frame->tracks == nullptr || cone > 0.03 || surface.smooth.y < 0.7 || has(surface.flags, FLAG_LEAFY)) return;
    Tracks* tracks = frame->tracks;
    float2 p = surface.position.xz;
    if (length(p - tracks->center) > tracks->radius) return;
    for (uint i = 0; i < tracks->count; i++) {
        Footprint print = tracks->prints[i];
        float2 away = p - print.place;
        if (dot(away, away) > 0.04 || abs(surface.position.y - print.height) > 0.25) continue;
        float2 local = besidePrint(print, p);
        float2 q = surface.place.xz;
        float2 ragged = (float2(valueNoise(q * 90.0), valueNoise(q * 90.0 + 31.0)) - 0.5) * 0.012;
        float age = frame->time - print.time;
        float fine = saturate(1.6 - cone * 90.0);
        float height = soleHeight(local, ragged);
        float pressed = saturate(-height);
        float soft = surface.soil * lerp(smoothstep(120.0, 60.0, age), 1.0, surface.snow);
        if (soft > 0.0) {
            const float STEP = 0.004;
            float2 rise = float2(soleHeight(local + float2(STEP, 0.0), ragged), soleHeight(local + float2(0.0, STEP), ragged)) - height;
            rise *= lerp(0.014, 0.034, surface.snow) / STEP * soft * fine;
            float2 slope = print.heading * rise.x + float2(-print.heading.y, print.heading.x) * (rise.y * print.side);
            surface.shading = normalize(surface.shading - float3(slope.x, 0.0, slope.y));
            surface.albedo *= lerp(float3(1.0), lerp(float3(0.48), float3(0.74, 0.79, 0.86), surface.snow), pressed * soft);
            surface.occlusion *= lerp(1.0, lerp(0.7, 0.5, surface.snow), pressed * soft);
        }
        float wet = sqrt(print.wet) * smoothstep(45.0, 8.0, age) * (1.0 - surface.soil * 0.6) * (1.0 - surface.snow);
        float soaked = smoothstep(0.35, 0.8, pressed + (valueNoise(q * 60.0) - 0.5) * 0.5) * wet;
        surface.albedo *= lerp(1.0, 0.5, soaked);
        surface.roughness = lerp(surface.roughness, 0.28, soaked);
    }
}

float2 splashRings(Frame* frame, float2 p) {
    float2 slope = float2(0.0);
    if (frame->tracks == nullptr) return slope;
    for (uint i = 0; i < SPLASHES; i++) {
        Splash splash = frame->tracks->splashes[i];
        float age = frame->time - splash.time;
        float size = clamp(splash.strength, 0.5, 2.0);
        float life = 2.2 * size;
        if (splash.strength <= 0.0 || age < 0.0 || age > life) continue;
        float2 away = p - splash.place;
        float radius = length(away);
        if (radius > 1.6 * size) continue;
        float front = radius - 0.08 - age * 0.5;
        float width = 190.0 / size;
        float packet = exp(-front * front * width) * smoothstep(0.0, 0.08, age) * pow(1.0 - age / life, 2.0);
        slope += away / max(radius, 1e-3) * (sin(front * 52.0 / sqrt(size)) * packet * 0.32 * size);
    }
    return slope;
}

float splashFoam(Frame* frame, float2 p) {
    float foam = 0.0;
    float2 q = p + frame->anchor.xz;
    if (frame->tracks == nullptr) return foam;
    for (uint i = 0; i < SPLASHES; i++) {
        Splash splash = frame->tracks->splashes[i];
        float age = (frame->time - splash.time) / (1.4 * max(splash.strength, 0.3));
        if (splash.strength <= 0.5 || age < 0.0 || age > 1.0) continue;
        float2 away = p - splash.place;
        float reach = splash.strength * (0.12 + age * 0.35);
        float inside = 1.0 - dot(away, away) / (reach * reach);
        if (inside > 0.0) foam = max(foam, smoothstep(0.35 + age * 0.4, 0.9, bubbles(q * 31.0 + valueNoise(q * 14.0) * 2.0 + splash.seed * 9.0) * 0.45 + valueNoise(q * 17.0 + age * 3.0) * 0.45 + inside * 0.4) * (1.0 - age));
    }
    return foam;
}

#endif
