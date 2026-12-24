#ifndef THRUST_FOGGING
#define THRUST_FOGGING
#include "scene.slang"

static const float STORM_HEIGHT = 320.0;

float3 applyFog(Frame* frame, float3 color, float3 direction, float distance) {
    if (STUDIO) return color;
    bool sky = distance >= FAR;
    float storm = frame->rain * 0.0022 + frame->snowfall * 0.0012;
    if (sky && storm <= 0.0) return color;
    float travelled = min(distance, 12000.0);
    float climb = travelled * direction.y / STORM_HEIGHT;
    float inside = abs(climb) < 1e-3 ? travelled : travelled * (1.0 - exp(-max(climb, -4.0))) / climb;
    inside *= exp(-max(frame->eye.y, 0.0) / STORM_HEIGHT);
    float thickness = storm * inside + (sky ? 0.0 : distance * (0.00012 + frame->mist * 0.00035));
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    return lerp(color, skyRadiance(frame, bent, lerp(4.0, 6.0, saturate(storm * 700.0))), 1.0 - exp(-thickness));
}

float3 applyVolume(Frame* frame, float3 color, float2 uv, float distance) {
    if ((frame->features & USE_VOLUME) == 0) return color;
    float4 fog = sampleFog(frame->fogSum, uv, fogSlice(distance) - 1.0);
    return color * fog.a + fog.rgb;
}

#endif
