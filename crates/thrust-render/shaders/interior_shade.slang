#define THRUST_NO_RAYS
#define THRUST_DIRECT
#include "interior_pixel.slang"
#include "lamp_maps.slang"
#include "reflectance.slang"

float4 roomLight(Frame* frame, float3 position, float3 normal, float3 shading) {
    float3 sum = frame->studioAmbient;
    float visible = 0.0;
    uint node = 0;
    for (uint i = nextLamp(frame, position, node); i != NO_LAMP; i = nextLamp(frame, position, node)) {
        bool beam = isBeam(frame, i);
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, i, position, shading, false, direction, distance);
        if (luminance(value) <= (beam ? 1e-4 : 1e-5)) continue;
        float share = dot(normal, direction) > 0.0 ? lampMap(frame, i, position, normal, distance) : 0.0;
        if (beam) visible = share;
        else sum += value * share;
    }
    return float4(sum, visible);
}

float3 roomColor(Frame* frame, uint2 pixel, float2 uv, float3 direction) {
    Hit hit = drawnHit(frame, pixel, direction);
    float distance = hit.valid ? hit.distance : FAR;
    float3 position = frame->eye + direction * distance;
    bool moving = false;
    float3 earlier = hit.valid ? earlierPoint(frame, hit, position, moving) : position;
    images[frame->depth][pixel] = float4(markMoving(distance, moving));
    images[frame->motion][pixel] = float4(projectPrevious(frame, earlier) - uv, 0.0, 0.0);
    if (!hit.valid) return frame->studioSky;
    startNotes(frame, pixel);
    Surface surface = resolveSurface(frame, hit, frame->eye, direction, pixelCone(frame, FAR, frame->size.y), true);
    sendNote(frame, pixel);
    float glow = max(surface.emission.r, max(surface.emission.g, surface.emission.b));
    if (has(surface.flags, FLAG_GLOW) || finished(surface.finish, FINISH_FLAME)) return surface.emission;
    float4 light = roomLight(frame, position, surface.smooth, surface.shading);
    float dim = 1.0 - saturate(luminance(light.rgb) / max(luminance(frame->studioAmbient), 1e-4));
    light.rgb += frame->studioAmbient * (dim * 0.8);
    float3 albedo = saturate(surface.albedo);
    if (glow > 0.002) {
        light.rgb += surface.emission / 0.02;
        albedo = float3(0.02);
    }
    float3 view = -direction;
    float3 f0 = lerp(float3(0.04), albedo, surface.metal);
    float3 direct = float3(0.0);
    float3 color = float3(0.0);
    if (frame->interior.beam != 0) {
        float3 key;
        float reach;
        direct = lampIrradiance(frame, frame->interior.beam - 1, position, surface.shading, false, key, reach) * light.a;
        color = keySpecular(surface.shading, view, key, f0, surface.roughness) * direct / max(saturate(dot(surface.shading, key)), 0.05);
    }
    float3 lit = (direct + light.rgb) * albedo;
    color += (1.0 - surface.metal) * albedo * (direct + light.rgb * surface.occlusion) + lit * (surface.metal * surface.occlusion);
    float openness = saturate(luminance(light.rgb) / max(luminance(skyAmbient(frame, surface.shading)), 1e-5));
    float3 reflected = skyRadiance(frame, reflect(direction, surface.shading), 2.0 + surface.roughness * 5.0) * (openness * surface.occlusion);
    return color + reflected * environmentScale(f0, surface.roughness, saturate(dot(surface.shading, view)));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    images[frame->hdr][id.xy] = float4(roomColor(frame, id.xy, uv, primaryDirection(frame, uv)), 1.0);
}
