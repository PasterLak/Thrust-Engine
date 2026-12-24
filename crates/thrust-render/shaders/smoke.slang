#ifndef THRUST_SMOKE
#define THRUST_SMOKE
#include "sky.slang"

static const float SMOKE_RISE = 13.0;
static const float SMOKE_FAR = 420.0;

float2 smokePath(Frame* frame, float height, float seed) {
    float2 heading = frame->windHeading;
    float lean = (0.1 + frame->wind) * (height * 0.55 + height * height * 0.1);
    float slow = height * 0.7 - frame->time * 0.75 + seed * 40.0;
    float sway = (sin(slow) * 0.07 + sin(slow * 2.3 + 1.7) * 0.03) * height;
    return heading * (lean + sin(slow * 1.4 + 0.6) * height * 0.05) + float2(-heading.y, heading.x) * sway;
}

float smokeRadius(float height) {
    return 0.2 + height * 0.15;
}

float smokeDensity(Frame* frame, float4 chimney, float3 p) {
    float height = p.y - chimney.y;
    if (height <= 0.0 || height >= SMOKE_RISE) return 0.0;
    float2 away = p.xz - chimney.xz - smokePath(frame, height, chimney.w);
    float radius = smokeRadius(height);
    if (dot(away, away) > radius * radius * 1.7) return 0.0;
    float3 flow = float3(away.x, height - frame->time * 1.15, away.y) + chimney.w * 57.0;
    float4 broad = volumeNoise(frame, flow * float3(0.13, 0.085, 0.13));
    float4 fine = volumeNoise(frame, flow.zxy * 0.37);
    away += (float2(broad.a, fine.a) - 0.5) * radius * 1.5;
    float inside = 1.0 - dot(away, away) / (radius * radius);
    float billows = broad.r * 0.65 + fine.r * 0.35;
    float ragged = lerp(0.45, 1.0, saturate(height * 0.25));
    float body = smoothstep(0.0, 0.55, saturate(inside) - (1.0 - billows) * ragged * 0.8);
    return body * smoothstep(0.0, 0.2, height) * smoothstep(SMOKE_RISE, SMOKE_RISE * 0.3, height) * 0.5 / radius;
}

float3 addSmoke(Frame* frame, float3 color, float3 origin, float3 direction, float distance, float dither) {
    if (STUDIO || frame->chimneyCount == 0) return color;
    static const int STEPS = 14;
    float2 end = smokePath(frame, SMOKE_RISE, 0.0);
    float wide = smokeRadius(SMOKE_RISE) + 0.75;
    float2 low = min(end, 0.0) - wide;
    float2 high = max(end, 0.0) + wide;
    float3 inverse = 1.0 / (abs(direction) < 1e-5 ? float3(1e-5) : direction);
    float3 ambient = float3(0.0);
    float3 sun = float3(0.0);
    bool prepared = false;
    float3 glow = float3(0.0);
    float kept = 1.0;
    for (uint i = 0; i < frame->chimneyCount; i++) {
        float4 chimney = frame->chimneys[i];
        float3 a = (chimney.xyz + float3(low.x, 0.0, low.y) - origin) * inverse;
        float3 b = (chimney.xyz + float3(high.x, SMOKE_RISE, high.y) - origin) * inverse;
        float3 first = min(a, b);
        float3 last = max(a, b);
        float near = max(max(first.x, first.y), max(first.z, 0.0));
        float far = min(min(last.x, last.y), min(last.z, min(distance, SMOKE_FAR)));
        if (near >= far) continue;
        float coarse = (far - near) / 10.0;
        float closest = 1e9;
        float middle = near;
        float width = 0.0;
        for (int probe = 0; probe <= 10; probe++) {
            float t = near + coarse * float(probe);
            float3 p = origin + direction * t;
            float height = clamp(p.y - chimney.y, 0.0, SMOKE_RISE);
            float gap = length(p.xz - chimney.xz - smokePath(frame, height, chimney.w)) - smokeRadius(height) * 1.3;
            if (gap >= closest) continue;
            closest = gap;
            middle = t;
            width = smokeRadius(height) * 1.6 / max(length(direction.xz), 0.35);
        }
        if (closest > coarse * 1.5) continue;
        near = max(near, middle - width - coarse);
        far = min(far, middle + width + coarse);
        float stride = (far - near) / STEPS;
        for (int step = 0; step < STEPS; step++) {
            float3 p = origin + direction * (near + (float(step) + dither) * stride);
            float density = smokeDensity(frame, chimney, p);
            if (density <= 0.001) continue;
            if (!prepared) {
                prepared = true;
                ambient = skyRadiance(frame, float3(0.0, 1.0, 0.0), 7.0);
                float mu = dot(direction, frame->lightDirection);
                float forward = 0.51 / pow(1.49 - 1.4 * mu, 1.5);
                sun = frame->lightColor * (0.2 + forward * 0.16);
            }
            float covered = smokeDensity(frame, chimney, p + frame->lightDirection * 0.55);
            float absorbed = exp(-density * stride * 1.9);
            float3 lit = (sun * exp(-covered * 2.6) + ambient * 0.85) * float3(0.8, 0.82, 0.86);
            glow += lit * (kept * (1.0 - absorbed));
            kept *= absorbed;
        }
    }
    return color * kept + glow;
}

#endif
