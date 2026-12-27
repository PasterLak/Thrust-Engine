#include "interior_glass.slang"
#include "layers.slang"
#include "air.slang"

float3 mirrorAbove(float3 direction, float3 facet, float3 normal) {
    float3 mirror = reflect(direction, facet);
    return dot(mirror, normal) < 0.01 ? normalize(mirror + normal * (0.01 - dot(mirror, normal))) : mirror;
}

bool isWindowLight(Light light) {
    return light.cookie == NO_LAMP && (light.flags & LAMP_SPOT) != 0 && light.color.b > light.color.r;
}

float3 roomGloss(Frame* frame, float3 position, float3 normal, float3 shading, float3 view, float3 f0, float roughness, float3 light) {
    float3 sum = float3(0.0);
    float open = 1e-4;
    float3 origin = offsetOrigin(position, normal, length(position - frame->eye));
    uint node = 0;
    for (uint i = nextLamp(frame, position, node); i != NO_LAMP; i = nextLamp(frame, position, node)) {
        if (isBeam(frame, i)) continue;
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, i, position, shading, false, direction, distance);
        if (luminance(value) <= 1e-5) continue;
        open += luminance(value) * saturate(dot(normal, direction)) / max(dot(shading, direction), 0.05);
        if (isWindowLight(frame->lights[i])) value *= 0.09;
        float3 shine = keySpecular(shading, view, direction, f0, max(roughness, 0.16)) * value / max(dot(shading, direction), 0.05);
        if (luminance(shine) * frame->exposure[0] > 0.001) {
            if (dot(normal, direction) <= 0.0) continue;
            shine *= traceVisibility(frame, origin, direction, max(distance - frame->lights[i].clearance, 0.0));
        }
        sum += shine;
    }
    return sum * saturate(luminance(light) / open);
}

float lampRelief(Frame* frame, float3 position, float3 normal, float3 shading) {
    float flat = 1e-4;
    float bent = 1e-4;
    uint node = 0;
    for (uint i = nextLamp(frame, position, node); i != NO_LAMP; i = nextLamp(frame, position, node)) {
        if (isBeam(frame, i)) continue;
        float3 direction;
        float distance;
        float weight = luminance(lampIrradiance(frame, i, position, normal, false, direction, distance));
        float facing = dot(normal, direction);
        if (weight <= 0.0 || facing <= 0.0) continue;
        flat += weight;
        bent += weight * saturate(dot(shading, direction)) / max(facing, 0.08);
    }
    return clamp(pow(bent / flat, 1.45), 0.1, 3.0);
}

float3 roomSurface(Frame* frame, uint2 pixel, float2 uv, float3 direction, RoomPixel room, float4 light) {
    float distance = room.distance;
    if (distance >= FAR) {
        writeGuides(frame, pixel, float3(0.5), float3(0.0), float3(0.0), 0.0, UNREACHED);
        return applyVolume(frame, frame->studioSky, uv, FOG_FAR);
    }
    float3 shading = room.shading;
    float3 normal = room.normal;
    float3 albedo = room.albedo;
    float roughness = room.roughness;
    float metal = room.metal;
    bool water = room.kind > 0.75;
    float3 position = frame->eye + direction * distance;
    float3 view = -direction;
    float dim = 1.0 - saturate(luminance(light.rgb) / max(luminance(frame->studioAmbient), 1e-4));
    light.rgb += frame->studioAmbient * (dim * 0.8);
    if (abs(room.kind - MATTE_KIND) < 0.03) {
        writeGuides(frame, pixel, albedo, float3(0.0), shading, 1.0, UNREACHED);
        return albedo * room.glow;
    }
    float3 seen = albedo * (1.0 - metal);
    float reached = UNREACHED;
    if (room.glow > 0.0) {
        light.rgb += albedo * (room.glow / 0.02);
        albedo = float3(0.02);
    }
    float3 f0 = lerp(float3(water ? 0.022 : 0.04), albedo, metal);
    float3 around = light.rgb;
    float3 gloss = roomGloss(frame, position, normal, shading, view, f0, roughness, around);
    if (!room.thin) light.rgb *= lampRelief(frame, position, normal, shading);

    float3 key = frame->lightDirection;
    float3 keyColor = float3(0.0);
    float3 direct = float3(0.0);
    bool torch = frame->interior.beam != 0;
    if (torch) {
        float reach;
        direct = lampIrradiance(frame, frame->interior.beam - 1, position, shading, room.thin, key, reach) * light.a;
        keyColor = direct / max(saturate(dot(shading, key)), 0.05);
    }
    float3 color = albedo * (1.0 - metal) * (direct + light.rgb * room.occlusion);
    float nv = saturate(dot(shading, view));
    bool fabric = room.sheen > 0.0;
    if (fabric) {
        float3 tint = sheenTint(room.sheen, albedo);
        float share = sheenShare(nv);
        color *= 1.0 - max(tint.r, max(tint.g, tint.b)) * share;
        color += tint * (direct * sheenShape(shading, view, key) + around * room.occlusion * share);
    } else {
        color += gloss * ((1.0 - 0.7 * room.coat) * room.occlusion * lerp(smoothstep(0.75, 0.3, roughness), 1.0, metal));
        if (torch) color += keySpecular(shading, view, key, f0, roughness) * keyColor;
    }
    float3 scale = environmentScale(f0, roughness, nv);
    bool gathered = reconstructs(frame);
    float3 facet = shading;
    if (gathered && !water && roughness > 0.08 && room.coat <= 0.0) {
        Random random = Random(pixel, frame->index, 5);
        facet = glossyNormal(shading, roughness, random.next2());
    }
    float3 origin = offsetOrigin(position, normal, distance);
    float3 reflected = around * (room.occlusion * lerp(0.15, 1.0, metal));
    bool mirrors = (frame->features & USE_REFLECTIONS) != 0;
    float sharp = room.coat > 0.0 ? 0.0 : gathered ? 1.0 - smoothstep(0.34, 0.52, roughness) : 1.0 - smoothstep(0.16, 0.34, roughness);
    if (sharp > 0.0 && (mirrors || water)) {
        startNotes(frame, pixel);
        float3 traced = mirroredRoom(frame, pixel, origin, mirrorAbove(direction, facet, normal), 0.0015 + roughness * 0.05, reached);
        sendNote(frame, pixel);
        reflected = lerp(reflected, traced, sharp * lerp(1.0, 0.75, metal));
    }
    color += reflected * scale;
    float3 outer = shading;
    if (room.coat > 0.0) {
        static const float3 VARNISH = float3(COAT_MIRROR);
        outer = normalize(lerp(shading, normal, 0.93));
        float over = coatShare(room.coat, dot(outer, view));
        float3 coated = around * (room.occlusion * 0.15);
        float mirrored = mirrors ? smoothstep(0.25, 0.45, room.coat) : 0.0;
        if (mirrored > 0.0) {
            startNotes(frame, pixel);
            coated = lerp(coated, mirroredRoom(frame, pixel, origin, mirrorAbove(direction, outer, normal), 0.0015 + COAT_ROUGHNESS * 0.05, reached), mirrored);
            sendNote(frame, pixel);
        }
        float3 shine = roomGloss(frame, position, normal, outer, view, VARNISH, COAT_ROUGHNESS, around);
        if (torch) shine += keySpecular(outer, view, key, VARNISH, COAT_ROUGHNESS) * keyColor;
        color = color * (1.0 - over) + coated * over + shine * room.coat;
        scale = scale * (1.0 - over) + over;
        roughness = lerp(roughness, COAT_ROUGHNESS, room.coat);
    }
    writeGuides(frame, pixel, seen, scale, outer, roughness, reached);
    return applyVolume(frame, color, uv, distance);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    RoomPixel room = readRoomPixel(frame, id.xy);
    float4 light = images[push.source][id.xy];
    float3 color = roomSurface(frame, id.xy, uv, direction, room, light);
    color = throughGlass(frame, id.xy, direction, room.distance, light.rgb, color);
    color = torchHaze(frame, color, direction, room.distance, hash21(float2(id.xy) + float(frame->index % 32) * 7.1));
    images[frame->hdr][id.xy] = float4(color, 1.0);
}
