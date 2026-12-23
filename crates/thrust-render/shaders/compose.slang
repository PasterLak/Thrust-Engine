#include "scene.slang"

float3 environmentScale(float3 f0, float roughness, float facing) {
    float4 r = roughness * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

float3 keySpecular(float3 normal, float3 view, float3 light, float3 f0, float roughness) {
    float3 h = normalize(view + light);
    float nl = saturate(dot(normal, light));
    float nv = max(dot(normal, view), 1e-3);
    float nh = saturate(dot(normal, h));
    float a = max(roughness * roughness, 0.003);
    float a2 = a * a;
    float d = nh * nh * (a2 - 1.0) + 1.0;
    float distribution = a2 / max(d * d, 1e-9);
    float visibility = 0.25 / max(lerp(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3);
    float3 fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, h)), 5.0);
    return min(distribution * visibility * nl, 60.0) * fresnel;
}

float3 applyFog(Frame* frame, float3 color, float3 direction, float distance) {
    if (frame->studio != 0) return color;
    float density = 0.00012 + frame->mist * 0.00035 + frame->rain * 0.0022;
    float amount = 1.0 - exp(-distance * density);
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    return lerp(color, skyRadiance(frame, bent, 4.0), amount);
}

float3 applyVolume(Frame* frame, float3 color, float2 uv, float distance) {
    if ((frame->features & USE_VOLUME) == 0) return color;
    float4 fog = sampleFog(frame->fogSum, uv, fogSlice(distance) - 1.0);
    return color * fog.a + fog.rgb;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    if (distance >= FAR) {
        images[frame->hdr][id.xy] = float4(applyVolume(frame, celestial(frame, direction, true), uv, FOG_FAR), 1.0);
        return;
    }
    float4 normals = images[frame->normals][id.xy];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    float4 packed = images[frame->albedo][id.xy];
    float4 material = images[frame->material][id.xy];
    float4 light = images[push.source][id.xy];
    float3 albedo = packed.rgb * packed.rgb;
    float roughness = packed.a;
    float metal = material.x;
    float glow = material.y * material.y * 16.0;
    bool water = material.z > 0.75;
    bool foliage = material.z > 0.25 && !water;
    float3 position = frame->eye + direction * distance;
    float3 view = -direction;
    if (frame->studio != 0) {
        float dim = 1.0 - saturate(luminance(light.rgb) / max(luminance(frame->studioAmbient), 1e-4));
        light.rgb += frame->studioAmbient * (dim * 0.8);
    }
    if (abs(material.z - MATTE_KIND) < 0.03) {
        float3 plain = albedo * glow;
        if (metal < 0.5) {
            float shade = pitShade(frame, position);
            float reach = smoothstep(7.0, 10.0, length(position.xz - frame->pitCenter.xz));
            float3 key = frame->lightColor * saturate(dot(shading, frame->lightDirection));
            bool inverted = frame->studioGlow > 0.0;
            plain = shade * (inverted ? float3(frame->studioGlow) : key * light.a + light.rgb);
            if (inverted) plain += key * (smoothstep(0.3, 1.0, 1.0 - light.a) * reach * frame->shadowGlow);
        }
        images[frame->hdr][id.xy] = float4(plain, 1.0);
        return;
    }
    if (glow > 0.0) {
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
    float3 color = albedo * (1.0 - metal) * (direct + light.rgb * material.w);

    float3 f0 = lerp(float3(water ? 0.022 : 0.04), albedo, metal);
    float nv = saturate(dot(shading, view));
    if (!foliage) color += keySpecular(shading, view, key, f0, roughness) * frame->lightColor * light.a;
    float3 scale = environmentScale(f0, roughness, nv);
    float3 mirror = reflect(direction, shading);
    if (dot(mirror, normal) < 0.01) mirror = normalize(mirror + normal * (0.01 - dot(mirror, normal)));
    float openness = saturate(luminance(light.rgb) / max(luminance(skyAmbient(frame, shading)), 1e-5));
    float3 reflected = skyRadiance(frame, mirror, 2.0 + roughness * 5.0) * min(openness, 1.0) * material.w;
    float sharp = 1.0 - smoothstep(0.16, 0.34, roughness);
    if (sharp > 0.0 && !foliage && ((frame->features & USE_REFLECTIONS) != 0 || water)) {
        float3 origin = offsetOrigin(position, normal, distance);
        Hit hit = traceClosest(frame, origin, mirror, 500.0, visibleMask(frame), 0.0015 + roughness * 0.05);
        float3 traced;
        if (hit.valid) {
            noting = ((id.x + frame->index * 5u) & 3) == 0 && ((id.y + (frame->index >> 2) * 3u) & 3) == 0;
            Surface surface = resolveSurface(frame, hit, origin, mirror, 0.0015 + roughness * 0.05, true);
            bool known;
            traced = shadeSecondary(frame, surface, cachedIndirect(frame, surface, known));
            traced += surface.albedo * allLamps(frame, surface.position, surface.shading);
            traced = applyFog(frame, traced, mirror, hit.distance);
        } else {
            traced = celestial(frame, mirror, false);
        }
        reflected = lerp(reflected, traced, sharp);
    }
    color += reflected * scale;
    float steady = water && frame->rain > 0.0 ? lerp(1.0, 0.3, frame->rain * saturate(1.5 - distance * 0.07)) : 1.0;
    images[frame->hdr][id.xy] = float4(applyVolume(frame, applyFog(frame, color, direction, distance), uv, distance), steady);
}
