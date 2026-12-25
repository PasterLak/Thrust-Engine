#ifndef THRUST_FOGGING
#define THRUST_FOGGING
#include "scene.slang"

static const float STORM_HEIGHT = 320.0;

float3 fogged(Frame* frame, float3 color, float3 direction, float distance) {
    if (STUDIO) return color;
    bool sky = distance >= FAR;
    float storm = (frame->rain * 0.0022 + frame->snowfall * 0.0012) * frame->air;
    if (sky && storm <= 0.0) return color;
    float travelled = min(distance, 12000.0);
    float climb = travelled * direction.y / STORM_HEIGHT;
    float inside = abs(climb) < 1e-3 ? travelled : travelled * (1.0 - exp(-max(climb, -4.0))) / climb;
    inside *= exp(-max(frame->eye.y - frame->home.y, 0.0) / STORM_HEIGHT);
    float thickness = storm * inside + (sky ? 0.0 : distance * frame->air * (0.00012 + frame->mist * 0.00035));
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

float3 applyFog(Frame* frame, float3 color, float3 direction, float distance) {
    return rainbowOver(frame, fogged(frame, color, direction, distance), direction, distance);
}

float3 applyVolume(Frame* frame, float3 color, float2 uv, float distance) {
    if ((frame->features & USE_VOLUME) == 0) return color;
    float4 fog = sampleFog(frame->fogSum, uv, fogSlice(distance) - 1.0);
    return color * fog.a + fog.rgb;
}

#endif
