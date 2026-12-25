#ifndef THRUST_VOLUMES
#define THRUST_VOLUMES
#include "sky.slang"
#include "smoke_common.slang"

float3 volumePath(Frame* frame, VolumeRecord volume, float height) {
    float2 heading = frame->windHeading;
    float2 own = frac(volume.seed * float2(0.618, 0.377));
    float lean = (0.65 + 0.35 * own.x) * (0.1 + frame->wind) * (height * 0.55 + height * height * 0.1);
    float slow = height * 0.7 - frame->time * volume.speed * 0.652 + volume.seed * 40.0;
    float sway = (sin(slow) * 0.07 + sin(slow * lerp(1.7, 2.9, own.y) + 1.7) * 0.03) * height;
    float2 bend = heading * (lean + sin(slow * lerp(0.9, 1.9, own.x) + 0.6) * height * 0.05) + float2(-heading.y, heading.x) * sway;
    return volume.position + volume.axis * height + float3(bend.x, 0.0, bend.y) * volume.drift;
}

float volumeDensity(Frame* frame, VolumeRecord volume, float3 p, out float height) {
    height = dot(p - volume.position, volume.axis);
    if (height <= 0.0 || height >= volume.reach) return 0.0;
    float3 away = p - volumePath(frame, volume, height);
    away -= volume.axis * dot(away, volume.axis);
    float radius = volume.radius + height * volume.spread;
    if (dot(away, away) > radius * radius * 1.7) return 0.0;
    float3 flow = (away + volume.axis * (height - frame->time * volume.speed)) * volume.detail + volume.seed * 57.0;
    float4 broad = volumeNoise(frame, flow * float3(0.13, 0.085, 0.13));
    float4 fine = volumeNoise(frame, flow.zxy * 0.37);
    away.xz += (float2(broad.a, fine.a) - 0.5) * radius * 1.5;
    float inside = 1.0 - dot(away, away) / (radius * radius);
    float billows = broad.r * 0.65 + fine.r * 0.35;
    float ragged = lerp(0.45, 1.0, saturate(height * volume.detail * 0.25));
    float body = smoothstep(0.0, 0.55, saturate(inside) - (1.0 - billows) * ragged * 0.8);
    float ends = smoothstep(0.0, volume.radius, height) * smoothstep(volume.reach, volume.reach * 0.3, height);
    if (volume.puffs > 0.0) {
        float beat = volumeNoise(frame, float3((height - frame->time * volume.speed) * 0.13, volume.seed * 0.37, volume.seed * 0.19)).r;
        body *= lerp(1.0, 0.12 + 0.88 * smoothstep(0.32, 0.6, beat), volume.puffs);
    }
    return body * ends * volume.density * 0.5 / radius;
}

float3 flameLight(Frame* frame, VolumeRecord volume, float3 p, out float heat) {
    heat = 0.0;
    float height = dot(p - volume.position, volume.axis);
    if (height <= 0.0 || height >= volume.reach) return float3(0.0);
    float rise = height / volume.reach;
    float3 away = p - volumePath(frame, volume, height);
    away -= volume.axis * dot(away, volume.axis);
    if (dot(away, away) > volume.radius * volume.radius * 1.7) return float3(0.0);
    float3 flow = (away + volume.axis * (height - frame->time * volume.speed)) * volume.detail + volume.seed * 57.0;
    float4 broad = volumeNoise(frame, flow * float3(0.15, 0.075, 0.15));
    float4 fine = volumeNoise(frame, flow * float3(0.42, 0.17, 0.42) + 0.31);
    float4 slow = volumeNoise(frame, float3(frame->time * 0.045, volume.seed, 0.2));
    away.xz += (float2(broad.a, fine.a) - 0.5) * volume.radius * (0.35 + 2.4 * rise);
    float width = volume.radius * lerp(0.8, 1.3, smoothstep(0.0, 0.2, rise)) * pow(1.0 - rise, 0.7);
    float tongues = broad.r * 0.55 + fine.r * 0.45;
    float body = 1.0 - length(away) / max(width, 1e-4) - (1.0 - tongues) * (0.6 + 1.5 * rise) + (slow.a - 0.5) * 0.5;
    heat = saturate(body * 1.7);
    float hot = saturate(heat * (1.25 - 0.75 * rise));
    float3 color = lerp(float3(1.0, 0.11, 0.008), float3(1.0, 0.34, 0.045), smoothstep(0.05, 0.4, hot));
    color = lerp(color, float3(1.0, 0.62, 0.2), smoothstep(0.4, 0.95, hot));
    float bed = smoothstep(0.1, 0.0, rise) * saturate(1.0 - length(away) / volume.radius) * smoothstep(0.35, 0.7, volumeNoise(frame, anchored(p) * 1.9 + frame->time * 0.01).r);
    return volume.glow * (color * (heat * (0.7 + 0.5 * hot)) + float3(1.0, 0.1, 0.008) * (bed * 0.8)) / volume.radius;
}

float3 addSmoke(Frame* frame, float3 color, float3 origin, float3 direction, float distance, float dither) {
    static const int MOST = 160;
    float3 ambient = skyRadiance(frame, float3(0.0, 1.0, 0.0), 7.0);
    float mu = dot(direction, frame->lightDirection);
    float3 sun = frame->lightColor * (0.2 + 0.0816 / pow(1.49 - 1.4 * mu, 1.5));
    float3 glow = float3(0.0);
    float kept = 1.0;
    for (uint i = 0; i < frame->smokeCount; i++) {
        SmokeBox box = frame->smoke[i];
        float2 span = smokeSpan(box, origin, direction, distance);
        if (span.x >= span.y) continue;
        float stride = max(box.cell * 0.85, (span.y - span.x) / float(MOST));
        float along = span.x + stride * dither;
        while (along < span.y && kept > 0.01) {
            float4 found = smokeAt(box, origin + direction * along);
            if (found.x + found.y < 0.01) {
                along += stride * 1.7;
                continue;
            }
            float passed = exp(-found.x * stride);
            float3 lit = (sun * (found.z * found.w) + ambient * (0.3 + 0.6 * found.z)) * box.color;
            glow += lit * (kept * (1.0 - passed)) + smokeFire(found.y) * (box.glow * 14.0 * kept * stride);
            kept *= passed;
            along += stride;
        }
    }
    return color * kept + glow;
}

float3 addVolumes(Frame* frame, float3 color, float3 origin, float3 direction, float distance, float dither, uint count) {
    if (STUDIO) return color;
    if (frame->smokeCount != 0) color = addSmoke(frame, color, origin, direction, distance, dither);
    if (count == 0) return color;
    static const float FEWEST = 14.0;
    static const float MOST = 40.0;
    float3 inverse = 1.0 / (abs(direction) < 1e-5 ? float3(1e-5) : direction);
    float3 ambient = float3(0.0);
    float3 sun = float3(0.0);
    bool prepared = false;
    float3 glow = float3(0.0);
    float kept = 1.0;
    for (uint i = 0; i < count && kept > 0.01; i++) {
        float3 a = (frame->volumes[i].low - origin) * inverse;
        float3 b = (frame->volumes[i].high - origin) * inverse;
        float3 first = min(a, b);
        float3 last = max(a, b);
        float near = max(max(first.x, first.y), max(first.z, 0.0));
        float far = min(min(last.x, last.y), min(last.z, distance));
        if (near >= far) continue;
        VolumeRecord volume = frame->volumes[i];
        float coarse = (far - near) / 10.0;
        float low = far;
        float high = near;
        float narrow = 1e9;
        for (int probe = 0; probe <= 10; probe++) {
            float t = near + coarse * float(probe);
            float3 p = origin + direction * t;
            float height = clamp(dot(p - volume.position, volume.axis), 0.0, volume.reach);
            float3 away = p - volumePath(frame, volume, height);
            away -= volume.axis * dot(away, volume.axis);
            float radius = volume.radius + height * volume.spread;
            float gap = length(away) - radius * 1.3;
            if (gap > coarse * 1.6) continue;
            low = min(low, t - coarse);
            high = max(high, t + coarse);
            narrow = min(narrow, radius);
        }
        near = max(near, low);
        far = min(far, high);
        if (near >= far) continue;
        if (volume.flame > 0.0) {
            const int FLAME_STEPS = 26;
            float pace = (far - near) / FLAME_STEPS;
            for (int lick = 0; lick < FLAME_STEPS; lick++) {
                float heat;
                float3 light = flameLight(frame, volume, origin + direction * (near + (float(lick) + dither) * pace), heat);
                glow += light * (kept * pace * volume.flame);
                kept *= exp(-heat * volume.density * pace / volume.radius);
            }
            continue;
        }
        int steps = int(clamp((far - near) / (narrow * 0.4), FEWEST, MOST));
        float stride = (far - near) / float(steps);
        for (int step = 0; step < steps && kept > 0.01; step++) {
            float3 p = origin + direction * (near + (float(step) + dither) * stride);
            float height;
            float density = volumeDensity(frame, volume, p, height);
            if (density <= 0.001) continue;
            if (!prepared) {
                prepared = true;
                ambient = skyRadiance(frame, float3(0.0, 1.0, 0.0), 7.0);
                float mu = dot(direction, frame->lightDirection);
                float forward = 0.51 / pow(1.49 - 1.4 * mu, 1.5);
                sun = frame->lightColor * (0.2 + forward * 0.16);
            }
            float above;
            float covered = volumeDensity(frame, volume, p + frame->lightDirection * volume.lightStep, above);
            float absorbed = exp(-density * stride * 1.9);
            float3 lit = (sun * exp(-covered * volume.lightStep * 4.73) + ambient * 0.85) * volume.color;
            float heat = 1.0 - height / volume.reach;
            lit += volume.glow * heat * heat;
            glow += lit * (kept * (1.0 - absorbed));
            kept *= absorbed;
        }
    }
    return color * kept + glow;
}

float volumeShadow(Frame* frame, float3 position, float3 direction, float dither) {
    if (STUDIO) return 1.0;
    float clear = frame->smokeCount != 0 ? smokeShadow(frame, position, direction) : 1.0;
    if (frame->plumeCount == 0) return clear;
    static const int STEPS = 6;
    float3 inverse = 1.0 / (abs(direction) < 1e-5 ? float3(1e-5) : direction);
    float depth = 0.0;
    for (uint i = 0; i < frame->plumeCount; i++) {
        float3 a = (frame->volumes[i].low - position) * inverse;
        float3 b = (frame->volumes[i].high - position) * inverse;
        float3 first = min(a, b);
        float3 last = max(a, b);
        float near = max(max(first.x, first.y), max(first.z, 0.0));
        float far = min(min(last.x, last.y), last.z);
        if (near >= far || frame->volumes[i].flame > 0.0) continue;
        VolumeRecord volume = frame->volumes[i];
        float stride = (far - near) / float(STEPS);
        for (int step = 0; step < STEPS; step++) {
            float height;
            depth += volumeDensity(frame, volume, position + direction * (near + (float(step) + dither) * stride), height) * stride;
        }
    }
    return clear * exp(-depth * 1.9);
}

#endif
