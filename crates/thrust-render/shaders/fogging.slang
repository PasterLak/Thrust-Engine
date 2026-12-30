#ifndef THRUST_FOGGING
#define THRUST_FOGGING
#include "scene.slang"

static const float STORM_HEIGHT = 320.0;

float3 fogged(Frame* frame, float3 color, float3 direction, float distance) {
    if (STUDIO) return color;
    if (hasOwnAir(frame)) return lerp(frame->studioSky, color, exp(-distance * frame->hazeDensity));
    bool sky = distance >= FAR;
    float storm = (frame->rain * 0.0022 + frame->snowfall * 0.0012) * frame->air;
    if (sky && storm <= 0.0) return color;
    float travelled = min(distance, 12000.0);
    float climb = travelled * direction.y / STORM_HEIGHT;
    float inside = abs(climb) < 1e-3 ? travelled : travelled * (1.0 - exp(-max(climb, -4.0))) / climb;
    inside *= exp(-max(frame->eye.y - frame->home.y, 0.0) / STORM_HEIGHT);
    float thickness = storm * inside + (sky ? 0.0 : distance * frame->air * ((frame->soil == nullptr ? 0.00012 : 0.0) + frame->mist * 0.00035));
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    return lerp(color, skyRadiance(frame, bent, lerp(4.0, 6.0, saturate(storm * 700.0))), 1.0 - exp(-thickness));
}

float3 rainbowOver(Frame* frame, float3 color, float3 direction, float distance) {
    if (STUDIO || QUIET || frame->rainbow <= 0.0) return color;
    float angle = degrees(acos(clamp(-dot(direction, frame->lightDirection), -1.0, 1.0)));
    if (angle > 56.0) return color;
    float3 bow = exp(-pow((angle - float3(42.3, 41.5, 40.7)) / float3(0.42, 0.42, 0.46), 2.0));
    float3 outer = exp(-pow((angle - float3(50.4, 51.8, 53.2)) / 0.8, 2.0)) * 0.22;
    float inside = smoothstep(42.0, 39.5, angle) * lerp(0.05, 0.14, smoothstep(20.0, 40.0, angle));
    float curtain = 1.0 - exp(-min(distance, 4000.0) / 420.0);
    return color + frame->lightColor * (bow + outer + inside) * (frame->rainbow * curtain * 0.05);
}

float3 airOver(Frame* frame, float3 color, float3 direction, float distance) {
    static const float SCALE = 8000.0;
    if (frame->soil == nullptr || distance >= FAR) return color;
    Globes* globes = frame->globes;
    uint i = frame->soil->globe;
    float radius = globes->sizes[i].y;
    float3 middle = globes->ways[i].xyz * (globes->ways[i].w * radius);
    float3 inside = direction * distance - middle;
    float3 up = normalize(inside);
    float3 sun = globes->suns[i].xyz;
    float air = frame->air;
    if (air < 1.0 && globes->sizes[i].w > 0.0) {
        float3 around = turnBack(globes->turns[i], up) + 9.0;
        float fine = 2.0 * frame->tanY / float(frame->size.y) * distance / radius;
        float veil = cloudShare(globes, i, around, roughNoise(around * 2.2, fine * 2.2), fine) * (1.0 - air);
        float day = smoothstep(-0.01, 0.02, dot(up, sun)) * saturate(dot(up, sun));
        color = lerp(color, float3(0.75) * SUNLIGHT * day, veil);
    }
    if (globes->grounds[i].w <= 0.0) return color;
    float low = max(length(inside) - radius, 0.0);
    float high = globes->sizes[i].x * radius;
    float rise = abs(high - low);
    float path = distance * exp(-low / SCALE);
    if (rise > 2.0) {
        float mean = SCALE * abs(exp(-low / SCALE) - exp(-high / SCALE)) / rise;
        path = min(distance, lerp(rise / max(-dot(direction, up), 0.06), distance, air)) * mean;
    }
    float3 passed = exp(-path * float3(6.0e-6, 1.1e-5, 2.1e-5));
    float3 level = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    float lit = SUNLIGHT * 0.33 * (1.0 - air) * smoothstep(-0.2, 0.35, dot(up, sun));
    float3 thrown = skyRadiance(frame, level, 3.0) + lerp(globes->airs[i].rgb, float3(0.5), 0.35) * lit;
    return color * passed + thrown * (1.0 - passed);
}

float3 applyFog(Frame* frame, float3 color, float3 direction, float distance) {
    color = airOver(frame, color, direction, distance);
    return rainbowOver(frame, fogged(frame, color, direction, distance), direction, distance);
}

float3 applyVolume(Frame* frame, float3 color, float2 uv, float distance) {
    if ((frame->features & USE_VOLUME) == 0) return color;
    float4 fog = sampleFog(frame->fogSum, uv, fogSlice(distance) - 1.0);
    return color * fog.a + fog.rgb;
}

#endif
