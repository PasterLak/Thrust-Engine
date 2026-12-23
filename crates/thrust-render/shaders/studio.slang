#ifndef THRUST_STUDIO
#define THRUST_STUDIO
#include "common.slang"

static const uint FLAG_SIEVE = FLAG_SHELL | FLAG_VEIL | FLAG_PORTAL;

float ramp(float value, float from, float to) {
    return saturate((value - from) / (to - from));
}

float pitShade(Frame* frame, float3 position) {
    float3 away = position - frame->pitCenter;
    float width = length(away.xz);
    if (frame->studioGlow > 0.0) return pow(min((1.0 - ramp(away.y, -6.4, 0.0)) * (1.0 - ramp(width, 4.0, 10.0)) * 1.25, 0.88), 2.2);
    return pow(ramp(away.y, -6.0, -3.0) * ramp(width, 2.0, 13.0), 2.2) * 0.5;
}

float portalPattern(Frame* frame, Material material, float2 uv) {
    float2 away = uv - 0.5;
    float2 polar = float2(length(away) * 2.0, atan2(away.y, away.x) / (2.0 * PI));
    float time = frame->time * 0.399;
    float first = sampleMap(material.albedo, polar + time * float2(1.0, -0.3), 1.0).r;
    float second = sampleMap(material.albedo, polar + time * float2(1.0, 0.2), 1.0).r;
    return lerp(pow(first, 0.4545), pow(second, 0.4545), 0.2);
}

float portalAlpha(Frame* frame, Material material, float2 uv) {
    float edge = saturate((0.5 - length(uv - 0.5)) * 4.718);
    if (edge <= 0.0) return 0.0;
    return lerp(portalPattern(frame, material, uv) * edge, edge, edge);
}

float3 portalColor(Frame* frame, Material material, float2 uv, float2 slant) {
    float reach = saturate(length(uv - 0.5));
    uv += slant * ((-1.4 * reach - 0.7) * 0.5 * (1.0 - reach));
    float pattern = portalPattern(frame, material, uv);
    float3 bright = material.color / max(1.0 - pattern, 0.02);
    float3 dark = material.color * pattern;
    float share = 0.899 * (1.0 - saturate(length(uv - 0.5))) * 1.5;
    return pow(saturate(lerp(bright, dark, share) * material.emissive), 2.2);
}

bool passesSieve(Frame* frame, Material material, float2 uv, bool front, float3 direction) {
    if ((material.flags & FLAG_SHELL) != 0) return !front;
    float noise = hash31(direction * 1511.0 + float(frame->index % 61) * 7.31);
    if ((material.flags & FLAG_PORTAL) != 0) return portalAlpha(frame, material, uv) > noise;
    return noise < 0.4;
}

#endif
