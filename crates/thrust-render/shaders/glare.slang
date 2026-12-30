#ifndef THRUST_GLARE
#define THRUST_GLARE
#include "sky.slang"

float2 lashes(float2 away, float distance, float seed) {
    float2 turn = away / max(distance, 1e-5);
    float broad = valueNoise(turn * 3.1 + seed);
    float middle = valueNoise(turn * 11.0 + seed * 1.7);
    float fine = valueNoise(turn * 37.0 + seed * 2.3);
    float strength = broad * (0.35 + middle) * (0.4 + fine);
    return float2(strength * strength * strength, 0.4 + 1.6 * middle * broad);
}

float gaze(float2 source, float sharpness, float least) {
    return lerp(least, 1.0, exp(-dot(source, source) * sharpness));
}

float3 lensFlare(Frame* frame, float2 uv, float aspect) {
    float3 sum = float3(0.0);
    float2 p = (uv - 0.5) * float2(aspect, 1.0);
    float2 ahead = (frame->ahead - 0.5) * float2(aspect, 1.0);
    float visible = frame->exposure[6];
    if (visible > 0.002) {
        float2 source = (float2(frame->exposure[4], frame->exposure[5]) - 0.5) * float2(aspect, 1.0);
        float veil = frame->backdrop != NO_TEXTURE || frame->studioExposure > 0.0 ? 1.0 : textures[frame->sky].SampleLevel(samplers[1], encodeSky(frame->lightDirection), 0.0).a;
        float3 power = frame->lightColor * (visible * veil * (1.0 - frame->rain) * gaze(source - ahead, 5.0, 0.18));
        float2 away = p - source;
        float distance = length(away);
        float3 spread = float3(1.06, 1.0, 0.93) * distance;
        float3 veiling = 0.0011 / (spread * spread + 0.0016) + 0.004 * exp(-spread * 5.5);
        float2 ray = lashes(away, distance, 4.7);
        float threads = ray.x * exp(-distance * 9.0 / ray.y) * smoothstep(0.004, 0.03, distance) * 0.3 * (1.0 - frame->night);
        sum += power * (veiling + threads);
    }
    if (frame->night > 0.0) {
        for (uint i = 0; i < min(frame->lightCount, 64u); i++) {
            float* slot = frame->exposure + 8 + i * 4;
            if (slot[2] < 0.002) continue;
            float2 source = (float2(slot[0], slot[1]) - 0.5) * float2(aspect, 1.0);
            float2 away = p - source;
            float distance = length(away);
            if (distance > 0.3) continue;
            float size = clamp(5.0 / max(slot[3], 1.0), 0.12, 1.0);
            float scaled = distance / size;
            float2 ray = lashes(away, distance, float(i) * 3.17 + 1.3);
            float threads = ray.x * exp(-scaled * 34.0 / ray.y) * smoothstep(0.002, 0.02, scaled) * 0.13;
            float3 halo = 0.00016 / (scaled * scaled * float3(0.9, 1.05, 1.3) + 0.0006) + 0.012 * exp(-scaled * 16.0);
            float amount = slot[2] * gaze(source - ahead, 12.0, 0.1) * smoothstep(0.3, 0.05, distance);
            float3 color = frame->lights[i].color;
            sum += pow(color / max(max(color.x, max(color.y, color.z)), 1e-4), 1.6) * amount * (halo * 1.8 + threads) * 0.6;
        }
    }
    return sum;
}

#endif
