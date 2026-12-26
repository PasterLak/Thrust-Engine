#ifndef THRUST_COMPOSITION
#define THRUST_COMPOSITION
#include "lights.slang"
#include "reflectance.slang"
#include "surfaces.slang"

float4 composite(Frame* frame, uint2 pixel, float2 uv, float3 direction, Primary primary, float4 light) {
    float distance = primary.distance;
    Random grain = Random(pixel, frame->index, 31);
    float dither = grain.next();
    if (distance >= FAR) {
        writeGuides(frame, pixel, float3(0.5), float3(0.0), float3(0.0), 0.0, UNREACHED);
        float3 sky = applyVolume(frame, addVolumes(frame, celestial(frame, direction, true), frame->eye, direction, distance, dither, frame->volumeCount), uv, FOG_FAR);
        return float4(sky, 1.0);
    }
    float3 shading = primary.shading;
    float3 normal = primary.normal;
    float3 albedo = primary.albedo;
    float roughness = primary.roughness;
    float metal = primary.metal;
    float glow = primary.glow;
    bool water = primary.kind > 0.75;
    bool foliage = primary.kind > 0.25 && !water;
    float3 position = frame->eye + direction * distance;
    float3 view = -direction;
    float3 seen = albedo * (1.0 - metal);
    float reach = UNREACHED;
    if (finished(FINISH_GILDED, FINISH_GILDED) && abs(primary.kind - GILDED_KIND) < 0.02) {
        light.rgb += glow;
    } else if (glow > 0.0) {
        float3 emission = albedo * glow;
        albedo = float3(0.02);
        light.rgb += emission / 0.02;
    }

    float3 key = frame->lightDirection;
    float facing = saturate(dot(shading, key));
    float3 direct = frame->lightColor * facing * light.a;
    if (foliage) {
        float front = saturate(dot(shading, key) * 0.8 + 0.2);
        float back = saturate(0.35 - dot(shading, key) * 0.65);
        float toward = pow(saturate(dot(direction, key)), 5.0);
        float3 tint = saturate(albedo * float3(1.55, 1.7, 0.7) + albedo.g * float3(0.12, 0.1, 0.0));
        direct = frame->lightColor * light.a * front;
        light.rgb += frame->lightColor * light.a * tint / max(albedo, 0.01) * (back * (0.35 + 1.5 * toward));
    }
    float3 color = albedo * (1.0 - metal) * (direct + light.rgb * primary.occlusion);

    float3 f0 = lerp(float3(water ? 0.022 : 0.04), albedo, metal);
    float nv = saturate(dot(shading, view));
    if (!foliage) color += keySpecular(shading, view, key, f0, roughness) * frame->lightColor * light.a;
    if (abs(primary.kind - SNOW_KIND) < 0.02 && light.a > 0.0) {
        color += snowGlitter(frame, position, shading, view, distance * pixelCone(frame, distance, frame->size.y)) * frame->lightColor * light.a;
    }
    float3 scale = environmentScale(f0, roughness, nv);
    bool gathered = reconstructs(frame);
    float3 facet = shading;
    if (gathered && !water && roughness > 0.08) {
        Random random = Random(pixel, frame->index, 5);
        facet = glossyNormal(shading, roughness, random.next2());
    }
    float3 mirror = reflect(direction, facet);
    if (dot(mirror, normal) < 0.01) mirror = normalize(mirror + normal * (0.01 - dot(mirror, normal)));
    float openness = saturate(luminance(light.rgb) / max(luminance(skyAmbient(frame, shading)), 1e-5));
    float3 reflected = skyRadiance(frame, mirror, 2.0 + roughness * 5.0) * min(openness, 1.0) * primary.occlusion;
    float sharp = gathered ? 1.0 - smoothstep(0.34, 0.52, roughness) : 1.0 - smoothstep(0.16, 0.34, roughness);
    if (sharp > 0.0 && !foliage && ((frame->features & USE_REFLECTIONS) != 0 || water)) {
        float3 origin = offsetOrigin(position, normal, distance);
        Hit hit = {};
        if (mirrorsScene(frame)) hit = traceClosest(frame, origin, mirror, 500.0, visibleMask(frame), 0.0015 + roughness * 0.05);
        float3 traced;
        if (hit.valid) {
            reach = hit.distance;
            startNotes(frame, pixel);
            Surface surface = resolveSurface(frame, hit, origin, mirror, 0.0015 + roughness * 0.05, true);
            sendNote(frame, pixel);
            bool known;
            traced = shadeSecondary(frame, surface, cachedIndirect(frame, surface, known));
            Random lampNoise = Random(pixel, frame->index, 41);
            traced += secondLamps(frame, surface, surface.shading, 1.0, lampNoise);
            traced = applyFog(frame, traced, mirror, hit.distance);
        } else {
            traced = celestial(frame, mirror, false);
        }
        Drifting drifting = particlesAlong(frame, origin, mirror, hit.valid ? hit.distance : 500.0, true);
        traced = traced * drifting.open + drifting.light;
        reflected = lerp(reflected, traced, sharp);
    }
    color += reflected * scale;
    writeGuides(frame, pixel, seen, scale, shading, roughness, reach);
    float steady = water && frame->rain > 0.0 ? lerp(1.0, 0.3, frame->rain * saturate(1.5 - distance * 0.07)) : 1.0;
    return float4(applyVolume(frame, addVolumes(frame, applyFog(frame, color, direction, distance), frame->eye, direction, distance, dither, frame->volumeCount), uv, distance), steady);
}

#endif
