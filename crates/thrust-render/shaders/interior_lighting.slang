#define THRUST_ROOM_LIGHT
#include "resampled.slang"
#include "interior_pixel.slang"
#include "occlusion.slang"

static const float ECHO = 0.45;

float3 indoorLight(Frame* frame, Surface surface, inout Random random) {
    bool known;
    float3 light = cachedIndirect(frame, surface, known);
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    if (!known) {
        light = frame->studioAmbient + sampleLamps(frame, surface.position, surface.normal, false, origin, random) * (1.0 + ECHO);
    } else if (frame->interior.beam != 0) {
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, frame->interior.beam - 1, surface.position, surface.normal, false, direction, distance);
        if (luminance(value) > 1e-4) light += value * traceVisibility(frame, origin, direction, max(distance - frame->lights[frame->interior.beam - 1].clearance, 0.0));
    }
    return surface.albedo * light + surface.emission;
}

Bounce roomBounce(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    Bounce bounce;
    bounce.sky = !hit.valid;
    bounce.position = direction;
    bounce.normal = -direction;
    bounce.radiance = frame->studioAmbient;
    if (hit.valid) {
        Surface surface = resolveSurface(frame, hit, origin, direction, 0.05, false);
        bounce.position = surface.position;
        bounce.normal = surface.normal;
        bounce.radiance = indoorLight(frame, surface, random);
    }
    float limit = 8.0 / max(frame->exposure[0], 1e-3);
    bounce.radiance *= min(1.0, limit / max(luminance(bounce.radiance), 1e-6));
    if (any(isnan(bounce.radiance)) || any(isinf(bounce.radiance))) bounce.radiance = float3(0.0);
    return bounce;
}

float torchVisible(Frame* frame, float3 position, float3 origin, float3 shading, bool thin, inout Random random) {
    if (frame->interior.beam == 0) return 0.0;
    uint torch = frame->interior.beam - 1;
    float3 toward;
    float reach;
    if (luminance(lampIrradiance(frame, torch, position, shading, thin, toward, reach)) <= 1e-4) return 0.0;
    float3 start = thin ? throughCloth(position, toward) : origin;
    return traceVisibility(frame, start, coneDirection(toward, 0.02 / reach, random.next2()), max(reach - frame->lights[torch].clearance, 0.0));
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    bool resampling = (frame->features & USE_RESAMPLING) != 0;
    float distance = images[frame->depth][id.xy].r;
    if (distance >= FAR) {
        images[frame->light][id.xy] = float4(0.0);
        if (resampling) frame->reservoirs[id.y * frame->size.x + id.x] = {};
        return;
    }
    Random random = Random(id.xy, frame->index, 1);
    float4 normals = images[frame->normals][id.xy];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    bool thin = isThinCloth(images[frame->material][id.xy]);
    float3 position = worldPosition(frame, id.xy, distance);
    float3 origin = offsetOrigin(position, normal, distance);
    float visible = torchVisible(frame, position, origin, shading, thin, random);

    uint rays = (frame->features & USE_BOUNCE) == 0 ? 0 : (frame->features & USE_MORE_RAYS) != 0 ? 2 : 1;
    Bounce fresh = {};
    float3 gathered = float3(0.0);
    float total = 0.0;
    for (uint ray = 0; ray < rays; ray++) {
        Bounce bounce = roomBounce(frame, origin, normal, shading, random);
        float weight = luminance(bounce.radiance);
        gathered += bounce.radiance / float(rays);
        total += weight;
        if (ray == 0 || random.next() * total < weight) fresh = bounce;
    }
    float3 indirect = gathered;
    float3 lamps;
    if (resampling) resampledLight(frame, id.xy, distance, position, origin, normal, shading, thin, fresh, total, rays, random, indirect, lamps);
    else lamps = sampleLamps(frame, position, normal, thin, origin, random, true);
    if (rays == 0) indirect = frame->studioAmbient;
    if ((frame->features & USE_OCCLUSION) != 0) indirect *= contactOcclusion(frame, id.xy, position, shading, distance, random);
    if (any(isnan(indirect)) || any(isinf(indirect))) indirect = frame->studioAmbient;
    float limit = 5.0 / max(frame->exposure[0], 1e-3);
    indirect *= min(1.0, limit / max(luminance(indirect), 1e-6));
    indirect += limitedLamps(lamps, limit);
    images[frame->light][id.xy] = float4(indirect, visible);
}
