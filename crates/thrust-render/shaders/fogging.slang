#ifndef THRUST_FOGGING
#define THRUST_FOGGING
#include "scene.slang"

float3 applyFog(Frame* frame, float3 color, float3 direction, float distance) {
    if (STUDIO) return color;
    float density = 0.00012 + frame->mist * 0.00035 + frame->rain * 0.0022 + frame->snowfall * 0.0026;
    float amount = 1.0 - exp(-distance * density);
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    return lerp(color, skyRadiance(frame, bent, 4.0), amount);
}

float3 applyVolume(Frame* frame, float3 color, float2 uv, float distance) {
    if ((frame->features & USE_VOLUME) == 0) return color;
    float4 fog = sampleFog(frame->fogSum, uv, fogSlice(distance) - 1.0);
    return color * fog.a + fog.rgb;
}

#endif
