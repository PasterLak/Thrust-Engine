#define THRUST_DIRECT
#include "primary.slang"
#include "composition.slang"
#include "occlusion.slang"
#include "bounce_common.slang"

float keyVisible(Frame* frame, uint2 pixel, float3 position, Primary primary, bool foliage) {
    float3 key = frame->lightDirection;
    float facing = dot(primary.normal, key);
    if (facing <= 0.0 && !foliage) return 0.0;
#ifndef THRUST_NO_RAYS
    if ((frame->features & USE_SHADOW_RAYS) != 0) {
        Random random = Random(pixel, frame->index, 2);
        float3 start = foliage ? leafOrigin(position, primary.normal, primary.shading, key, primary.distance)
                               : offsetOrigin(position, primary.normal, primary.distance);
        return sunVisibility(frame, start, key, 900.0, random);
    }
#endif
    return sunMap(frame, position, facing < 0.0 ? -primary.normal : primary.normal);
}

float4 directLight(Frame* frame, uint2 pixel, float3 position, Primary primary) {
    bool foliage = primary.kind > 0.25 && primary.kind < 0.75;
    float visible = keyVisible(frame, pixel, position, primary, foliage);
    if (visible > 0.0) visible *= cloudShadow(frame, position);
    float3 light = skyAmbient(frame, primary.shading) * (DIRECT_AMBIENT + frame->fill);
    if ((frame->features & USE_BOUNCE) != 0) {
        float4 bounced = bouncedLight(frame, pixel, primary.normal, position - frame->eye);
        light = light * bounced.a + bounced.rgb;
    } else if ((frame->features & USE_OCCLUSION) != 0) {
        Random random = Random(pixel, frame->index, 1);
        light *= contactOcclusion(frame, pixel, position, primary.shading, primary.distance, random);
    }
    uint node = 0;
    for (uint lamp = nextLamp(frame, position, node); lamp != NO_LAMP; lamp = nextLamp(frame, position, node)) {
        float3 toward;
        float span;
        light += lampIrradiance(frame, lamp, position, primary.shading, foliage, toward, span);
    }
    return float4(light, visible);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    Primary primary = resolvePrimary(frame, id.xy, uv, direction);
    if (push.source != 0) storePrimary(frame, id.xy, primary);
    float4 light = float4(0.0);
    if (primary.distance < FAR) light = directLight(frame, id.xy, frame->eye + direction * primary.distance, primary);
    images[frame->hdr][id.xy] = composite(frame, id.xy, uv, direction, primary, light);
}
