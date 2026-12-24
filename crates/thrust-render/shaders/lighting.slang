#include "resample.slang"

Surface struckSurface(Frame* frame, Hit hit, float3 origin, float3 direction, float spread) {
    Surface surface = resolveSurface(frame, hit, origin, direction, spread, false);
    if ((surface.flags & FLAG_LIGHT) != 0) surface.emission = float3(0.0);
    return surface;
}

float3 bounceLight(Frame* frame, Surface surface, inout Random random) {
    bool known;
    float3 cached = cachedIndirect(frame, surface, known);
    if (known || (frame->features & USE_BOUNCE) == 0) return cached;
    float3 direction = cosineDirection(surface.normal, random.next2());
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    Hit hit = traceClosest(frame, origin, direction, 60.0, MASK_CASTERS, 0.05);
    if (!hit.valid) return skyRadiance(frame, direction, 5.0);
    Surface next = struckSurface(frame, hit, origin, direction, 0.1);
    if (frame->steadyLamps == 0) return shadeSecondary(frame, next, skyAmbient(frame, next.normal) * 0.4);
    float3 last = cachedIndirect(frame, next, known);
    if (!known) {
        float3 upward = cosineDirection(next.normal, random.next2());
        float open = traceVisibility(frame, offsetOrigin(next.position, next.normal, 1.0), upward, 150.0);
        last = open > 0.0 ? skyRadiance(frame, upward, 5.0) : float3(0.0);
    }
    return shadeSecondary(frame, next, last) + secondLamps(frame, next, next.normal, 0.6, random);
}

float3 gather(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    if (hit.valid) {
        Surface surface = struckSurface(frame, hit, origin, direction, 0.05);
        return shadeSecondary(frame, surface, bounceLight(frame, surface, random)) + secondLamps(frame, surface, surface.normal, 0.6, random);
    }
    return skyRadiance(frame, direction, 3.0);
}

Bounce firstBounce(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random, out float weight) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    Bounce bounce;
    bounce.sky = !hit.valid;
    bounce.position = direction;
    bounce.normal = -direction;
    if (hit.valid) {
        Surface surface = struckSurface(frame, hit, origin, direction, 0.05);
        bounce.position = surface.position;
        bounce.normal = surface.normal;
        bounce.radiance = shadeSecondary(frame, surface, bounceLight(frame, surface, random)) + secondLamps(frame, surface, surface.normal, 0.6, random);
    } else {
        bounce.radiance = skyRadiance(frame, direction, 3.0);
    }
    float limit = 8.0 / max(frame->exposure[0], 1e-3);
    bounce.radiance *= min(1.0, limit / max(luminance(bounce.radiance), 1e-6));
    if (any(isnan(bounce.radiance)) || any(isinf(bounce.radiance))) bounce.radiance = float3(0.0);
    weight = luminance(bounce.radiance);
    return bounce;
}

bool shines(Frame* frame, uint lamp) {
    return (frame->lights[lamp].flags & LAMP_SHINING) != 0;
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
    if (lampsLit(frame)) {
        uint node = 0;
        for (uint i = nextLamp(frame, position, node); i != NO_LAMP; i = nextLamp(frame, position, node)) {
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
            if (shines(frame, chosen.lamp)) {
                chosen.lampKnown = false;
            } else {
                lampSample(frame, chosen.lamp, position, origin, shading, foliage, random, toward, span);
                lampTotal *= traceVisibility(frame, origin, toward, max(span, 0.0));
            }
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
        float3 value = lampSample(frame, chosen.lamp, position, origin, shading, foliage, random, toward, span);
        if (!chosen.lampKnown || shines(frame, chosen.lamp)) value *= traceVisibility(frame, origin, toward, max(span, 0.0));
        lamps = value * chosen.lampWeight;
    }
}

float contactOcclusion(Frame* frame, uint2 pixel, float3 position, float3 normal, float distance, inout Random random) {
    static const int TAPS = 6;
    float radius = clamp(distance * 0.03, 0.25, 1.2);
    float reach = min(radius / distance * float(frame->size.y) * 0.8, 90.0);
    float angle = random.next() * 2.0 * PI;
    float start = random.next();
    float sum = 0.0;
    for (int i = 0; i < TAPS; i++) {
        float turn = angle + float(i) * 2.39996;
        float2 offset = float2(cos(turn), sin(turn)) * reach * (float(i) + start + 0.2) / float(TAPS);
        int2 tap = int2(pixel) + int2(offset);
        if (any(tap < 0) || any(tap >= int2(frame->size))) continue;
        float depth = images[frame->depth][tap].r;
        if (depth >= FAR) continue;
        float3 away = worldPosition(frame, uint2(tap), depth) - position;
        float size = length(away);
        sum += saturate(dot(normal, away) / max(size, 1e-4) - 0.12) * saturate(1.0 - size / radius);
    }
    return saturate(1.0 - sum * 2.6 / float(TAPS));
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
    } else if ((frame->features & USE_RESAMPLING) != 0) {
        resampledLight(frame, id.xy, distance, position, origin, normal, shading, foliage, rays, random, indirect, lamps);
    } else {
        for (uint ray = 0; ray < rays; ray++) indirect += gather(frame, origin, normal, shading, random) / float(rays);
        lamps = sampleLamps(frame, position, shading, foliage, origin, random);
    }
    if ((frame->features & USE_OCCLUSION) != 0) indirect *= contactOcclusion(frame, id.xy, position, shading, distance, random);
    indirect += lamps;
    if (any(isnan(indirect)) || any(isinf(indirect))) indirect = skyAmbient(frame, shading) * 0.4;
    float limit = 5.0 / max(frame->exposure[0], 1e-3);
    indirect *= min(1.0, limit / max(luminance(indirect), 1e-6));
    images[frame->light][id.xy] = float4(indirect, visible);
}
