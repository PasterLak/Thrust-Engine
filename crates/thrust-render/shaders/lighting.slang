#ifndef THRUST_SHARED
#define THRUST_SHARED
static const bool SHARED = false;
#endif
#ifndef THRUST_PLAIN
#define THRUST_PLAIN
static const bool PLAIN = false;
#endif
static const float PLAIN_SHARE = 0.8;
#include "resample.slang"
#include "lamps.slang"
#include "bounce.slang"
#include "occlusion.slang"

Bounce firstBounce(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random, out float weight) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    Bounce bounce;
    bounce.sky = !hit.valid;
    bounce.position = direction;
    bounce.normal = -direction;
    if (hit.valid) {
        Surface surface = resolveSurface(frame, hit, origin, direction, 0.05, false);
        bounce.position = surface.position;
        bounce.normal = surface.normal;
        bounce.radiance = shadeSecondary(frame, surface, bounceLight(frame, surface, random)) + surface.albedo * allLamps(frame, surface.position, surface.normal) * 0.6;
    } else {
        bounce.radiance = skyRadiance(frame, direction, 3.0);
    }
    float limit = 8.0 / max(frame->exposure[0], 1e-3);
    bounce.radiance *= min(1.0, limit / max(luminance(bounce.radiance), 1e-6));
    if (any(isnan(bounce.radiance)) || any(isinf(bounce.radiance))) bounce.radiance = float3(0.0);
    weight = luminance(bounce.radiance);
    return bounce;
}

float lampVisible(Frame* frame, float3 origin, float3 toward, float span, inout Random random) {
    return traceVisibility(frame, origin, coneDirection(toward, 0.08 / span, random.next2()), max(span - 0.35, 0.0));
}

void resampledLight(Frame* frame, uint2 pixel, float distance, float3 position, float3 origin, float3 normal, float3 shading, bool foliage, uint rays, inout Random random, out float3 indirect, out float3 lamps) {
    Chosen chosen = {};
    float total = 0.0;
    float lampTotal = 0.0;
    chosen.bounceKnown = true;
    for (uint ray = 0; ray < rays; ray++) {
        float weight;
        Bounce bounce = firstBounce(frame, origin, normal, shading, random, weight);
        total += weight;
        if (ray == 0 || random.next() * total < weight) {
            chosen.bounce = bounce;
            chosen.target = bounceTarget(position, shading, bounce);
        }
    }
    chosen.count = float(rays);

    chosen.lamp = 0xffffffff;
    chosen.lampKnown = true;
    float3 toward;
    float span;
    if (frame->night > 0.0 && frame->lightCount > 0) {
        for (uint i = 0; i < frame->lightCount; i++) {
            float weight = luminance(lampIrradiance(frame, i, position, shading, foliage, toward, span));
            if (weight <= 0.0) continue;
            lampTotal += weight;
            if (random.next() * lampTotal < weight) {
                chosen.lamp = i;
                chosen.lampTarget = weight;
            }
        }
        chosen.lampCount = 1.0;
        if (lampTotal > 1e-6) {
            lampIrradiance(frame, chosen.lamp, position, shading, foliage, toward, span);
            lampTotal *= lampVisible(frame, origin, toward, span, random);
        }
    }

    reuse(frame, pixel, distance, position, normal, shading, foliage, random, chosen, total, lampTotal);

    chosen.weight = chosen.target > 1e-7 ? total / (chosen.count * chosen.target) : 0.0;
    float3 away = chosen.bounce.sky ? chosen.bounce.position : chosen.bounce.position - position;
    float reach = chosen.bounce.sky ? 150.0 : length(away);
    away /= chosen.bounce.sky ? 1.0 : max(reach, 1e-4);
    chosen.lampWeight = chosen.lampTarget > 1e-7 ? lampTotal / (chosen.lampCount * chosen.lampTarget) : 0.0;
    frame->reservoirs[pixel.y * frame->size.x + pixel.x] = pack(chosen, position);
    if (!chosen.bounceKnown && chosen.weight > 0.0) {
        chosen.weight *= dot(away, normal) > 0.0 ? traceVisibility(frame, origin, away, reach * 0.985 - 0.01) : 0.0;
    }
    indirect = chosen.bounce.radiance * (saturate(dot(shading, away)) / PI * chosen.weight);

    lamps = float3(0.0);
    if (chosen.lampWeight > 0.0) {
        float3 value = lampIrradiance(frame, chosen.lamp, position, shading, foliage, toward, span);
        if (!chosen.lampKnown) chosen.lampWeight *= lampVisible(frame, origin, toward, span, random);
        lamps = value * chosen.lampWeight;
    }
}

bool borrowBounce(Frame* frame, uint2 pixel, float distance, float3 position, float3 normal, float3 shading, out float3 indirect) {
    static const float ENOUGH = 0.02;
    float2 place = (float2(pixel) - float2(gatherOffset(frame))) * 0.5;
    int2 base = int2(floor(place));
    float2 f = place - float2(base);
    int2 cells = int2(frame->size + 1) / 2;
    float scale = 1.0 / (distance * 0.006 + 0.02);
    float weightSum = 0.0;
    indirect = float3(0.0);
    for (int i = 0; i < 4; i++) {
        int2 offset = int2(i & 1, i >> 1);
        int2 cell = base + offset;
        if (any(cell < 0) || any(cell >= cells)) continue;
        int2 source = gatherPixel(frame, cell);
        float reach = images[frame->depth][source].r;
        if (reach >= FAR) continue;
        float3 away = worldPosition(frame, uint2(source), reach) - position;
        float weight = (offset.x == 1 ? f.x : 1.0 - f.x) * (offset.y == 1 ? f.y : 1.0 - f.y) + 0.01;
        weight *= exp(-abs(dot(away, normal)) * scale);
        float facing = saturate(dot(decodeOct(images[frame->normals][source].xy), shading));
        weight *= facing * facing * facing * facing;
        indirect += images[frame->filterB][cell].rgb * weight;
        weightSum += weight;
    }
    indirect /= max(weightSum, 1e-6);
    return weightSum > ENOUGH;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    if (distance >= FAR) {
        images[frame->light][id.xy] = float4(0.0);
        if ((frame->features & USE_RESAMPLING) != 0) frame->reservoirs[id.y * frame->size.x + id.x] = {};
        return;
    }
    Random random = Random(id.xy, frame->index, 1);
    float4 normals = images[frame->normals][id.xy];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    float4 material = images[frame->material][id.xy];
    bool foliage = material.z > 0.25 && material.z < 0.75;
    float3 position = worldPosition(frame, id.xy, distance);
    float3 origin = offsetOrigin(position, normal, distance);

    float visible = 0.0;
    float3 key = frame->lightDirection;
    if (dot(normal, key) > 0.0 || foliage) {
        float3 start = foliage ? leafOrigin(position, normal, shading, key, distance) : origin;
        visible = sunVisibility(frame, start, coneDirection(key, frame->lightAngle, random.next2()), 900.0, random) * cloudShadow(frame, position);
    }

    uint rays = (frame->features & USE_MORE_RAYS) != 0 ? 2 : 1;
    float3 indirect = float3(0.0);
    float3 lamps = float3(0.0);
    if (STUDIO) {
        indirect = skyRadiance(frame, shading, 3.0);
        lamps = sampleLamps(frame, position, shading, foliage, origin, random);
    } else if (SHARED) {
        if (PLAIN || !borrowBounce(frame, id.xy, distance, position, normal, shading, indirect)) indirect = skyAmbient(frame, shading) * (PLAIN ? PLAIN_SHARE : 0.4);
        lamps = sampleLamps(frame, position, shading, foliage, origin, random);
    } else if ((frame->features & USE_RESAMPLING) != 0) {
        resampledLight(frame, id.xy, distance, position, origin, normal, shading, foliage, rays, random, indirect, lamps);
    } else {
        for (uint ray = 0; ray < rays; ray++) indirect += gather(frame, origin, normal, shading, random) / float(rays);
        lamps = sampleLamps(frame, position, shading, foliage, origin, random);
    }
    if (frame->fill > 0.0) indirect += skyAmbient(frame, shading) * frame->fill;
    if ((frame->features & USE_OCCLUSION) != 0) indirect *= contactOcclusion(frame, id.xy, position, shading, distance, random);
    indirect += lamps;
    if (any(isnan(indirect)) || any(isinf(indirect))) indirect = skyAmbient(frame, shading) * 0.4;
    float limit = 5.0 / max(frame->exposure[0], 1e-3);
    indirect *= min(1.0, limit / max(luminance(indirect), 1e-6));
    images[frame->light][id.xy] = float4(indirect, visible);
}
