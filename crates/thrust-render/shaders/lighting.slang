#include "scene.slang"

float3 sampleLamps(Frame* frame, float3 position, float3 normal, bool foliage, float3 origin, inout Random random) {
    if (frame->night <= 0.0 || frame->lightCount == 0) return float3(0.0);
    float total = 0.0;
    float chosenWeight = 0.0;
    float3 chosen = float3(0.0);
    float3 chosenDirection = float3(0.0);
    float chosenDistance = 0.0;
    for (uint i = 0; i < frame->lightCount; i++) {
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, i, position, normal, foliage, direction, distance);
        float weight = luminance(value);
        if (weight <= 0.0) continue;
        total += weight;
        if (random.next() * total < weight) {
            chosen = value;
            chosenWeight = weight;
            chosenDirection = direction;
            chosenDistance = distance;
        }
    }
    if (chosenWeight <= 1e-6) return float3(0.0);
    float3 aim = coneDirection(chosenDirection, 0.08 / chosenDistance, random.next2());
    float visible = traceVisibility(frame, origin, aim, max(chosenDistance - 0.35, 0.0));
    return chosen * (visible * total / chosenWeight);
}

float3 bounceLight(Frame* frame, Surface surface, inout Random random) {
    bool known;
    float3 cached = cachedIndirect(frame, surface, known);
    if (known || (frame->features & USE_BOUNCE) == 0) return cached;
    float3 direction = cosineDirection(surface.normal, random.next2());
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    Hit hit = traceClosest(frame, origin, direction, 60.0, MASK_CASTERS, 0.05);
    if (!hit.valid) return skyRadiance(frame, direction, 5.0);
    Surface next = resolveSurface(frame, hit, origin, direction, 0.1, false);
    return shadeSecondary(frame, next, skyAmbient(frame, next.normal) * 0.4);
}

float3 gather(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    if (hit.valid) {
        Surface surface = resolveSurface(frame, hit, origin, direction, 0.05, false);
        return shadeSecondary(frame, surface, bounceLight(frame, surface, random)) + surface.albedo * allLamps(frame, surface.position, surface.normal) * 0.6;
    }
    return skyRadiance(frame, direction, 3.0);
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
        float3 start = foliage && dot(normal, key) < 0.0 ? offsetOrigin(position, -normal, distance) : origin;
        visible = traceVisibility(frame, start, coneDirection(key, frame->lightAngle, random.next2()), 900.0) * cloudShadow(frame, position);
    }

    uint rays = (frame->features & USE_MORE_RAYS) != 0 ? 2 : 1;
    float3 indirect = float3(0.0);
    for (uint ray = 0; ray < rays; ray++) indirect += gather(frame, origin, normal, shading, random) / float(rays);
    if ((frame->features & USE_OCCLUSION) != 0) indirect *= contactOcclusion(frame, id.xy, position, shading, distance, random);
    indirect += sampleLamps(frame, position, shading, foliage, origin, random);
    if (any(isnan(indirect)) || any(isinf(indirect))) indirect = skyAmbient(frame, shading) * 0.4;
    float limit = 5.0 / max(frame->exposure[0], 1e-3);
    indirect *= min(1.0, limit / max(luminance(indirect), 1e-6));
    images[frame->light][id.xy] = float4(indirect, visible);
}
