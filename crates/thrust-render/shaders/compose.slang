#include "lights.slang"
#include "volumes.slang"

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

bool reconstructs(Frame* frame) {
    return (frame->features & USE_RECONSTRUCTION) != 0;
}

void writeGuides(Frame* frame, uint2 pixel, float3 diffuse, float3 specular, float3 normal, float roughness, float reach) {
    if (!reconstructs(frame)) return;
    images[frame->guideDiffuse][pixel] = float4(diffuse, 1.0);
    images[frame->guideSpecular][pixel] = float4(specular, 1.0);
    images[frame->guideNormals][pixel] = float4(normal, roughness);
    images[frame->guideDistance][pixel] = float4(reach);
}

float3 glossyNormal(float3 normal, float roughness, float2 u) {
    float a = roughness * roughness;
    float cosine = sqrt((1.0 - u.x) / (1.0 + (a * a - 1.0) * u.x));
    float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
    float turn = 2.0 * PI * u.y;
    float3 t, b;
    basis(normal, t, b);
    return normalize(t * (sine * cos(turn)) + b * (sine * sin(turn)) + normal * cosine);
}

static const float UNREACHED = 65504.0;

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    Random grain = Random(id.xy, frame->index, 31);
    float dither = grain.next();
    if (distance >= FAR) {
        writeGuides(frame, id.xy, float3(0.5), float3(0.0), float3(0.0), 0.0, UNREACHED);
        float3 sky = applyVolume(frame, addVolumes(frame, celestial(frame, direction, true), frame->eye, direction, distance, dither), uv, FOG_FAR);
        if (STUDIO) sky = finishStudio(frame, sky, direction, 1e9);
        images[frame->hdr][id.xy] = float4(sky, 1.0);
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
    if (STUDIO) {
        float dim = 1.0 - saturate(luminance(light.rgb) / max(luminance(frame->studioAmbient), 1e-4));
        light.rgb += frame->studioAmbient * (dim * 0.8);
    }
    if (STUDIO && abs(material.z - MATTE_KIND) < 0.03) {
        float3 plain = albedo * glow;
        if (metal < 0.5) {
            float shade = pitShade(frame, position);
            float reach = smoothstep(7.0, 10.0, length(position.xz - frame->pitCenter.xz));
            float3 key = frame->lightColor * saturate(dot(shading, frame->lightDirection));
            bool inverted = frame->studioGlow > 0.0;
            plain = shade * (inverted ? float3(frame->studioGlow) : key * light.a + light.rgb);
            if (inverted) plain += key * (smoothstep(0.3, 1.0, 1.0 - light.a) * reach * frame->shadowGlow);
        }
        writeGuides(frame, id.xy, albedo, float3(0.0), shading, 1.0, UNREACHED);
        images[frame->hdr][id.xy] = float4(finishStudio(frame, plain, direction, distance), 1.0);
        return;
    }
    float3 seen = albedo * (1.0 - metal);
    float reach = UNREACHED;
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
    if (!STUDIO && abs(material.z - SNOW_KIND) < 0.02 && light.a > 0.0) {
        color += snowGlitter(frame, position, shading, view, distance * 2.0 * frame->tanY / float(frame->size.y)) * frame->lightColor * light.a;
    }
    float3 scale = environmentScale(f0, roughness, nv);
    bool gathered = reconstructs(frame);
    float3 facet = shading;
    if (gathered && !water && roughness > 0.08) {
        Random random = Random(id.xy, frame->index, 5);
        facet = glossyNormal(shading, roughness, random.next2());
    }
    float3 mirror = reflect(direction, facet);
    if (dot(mirror, normal) < 0.01) mirror = normalize(mirror + normal * (0.01 - dot(mirror, normal)));
    float openness = saturate(luminance(light.rgb) / max(luminance(skyAmbient(frame, shading)), 1e-5));
    float3 above = skyRadiance(frame, mirror, 2.0 + roughness * 5.0);
    float3 reflected = (frame->steadyLamps > 0 ? min(above, light.rgb) : above * min(openness, 1.0)) * material.w;
    float sharp = gathered ? 1.0 - smoothstep(0.34, 0.52, roughness) : 1.0 - smoothstep(0.16, 0.34, roughness);
    if (sharp > 0.0 && !foliage && ((frame->features & USE_REFLECTIONS) != 0 || water)) {
        float3 origin = offsetOrigin(position, normal, distance);
        Hit hit = traceClosest(frame, origin, mirror, 500.0, visibleMask(frame), 0.0015 + roughness * 0.05);
        float3 traced;
        if (hit.valid) {
            reach = hit.distance;
            noting = ((id.x + frame->index * 5u) & 3) == 0 && ((id.y + (frame->index >> 2) * 3u) & 3) == 0;
            Surface surface = resolveSurface(frame, hit, origin, mirror, 0.0015 + roughness * 0.05, true);
            bool known;
            traced = shadeSecondary(frame, surface, cachedIndirect(frame, surface, known));
            Random lampNoise = Random(id.xy, frame->index, 41);
            traced += secondLamps(frame, surface, surface.shading, 1.0, lampNoise);
            traced = applyFog(frame, traced, mirror, hit.distance);
        } else {
            traced = celestial(frame, mirror, false);
        }
        reflected = lerp(reflected, traced, sharp);
    }
    color += reflected * scale;
    writeGuides(frame, id.xy, seen, scale, shading, roughness, reach);
    if (STUDIO) color = finishStudio(frame, addHaze(frame, color, position.y), direction, distance);
    float steady = water && frame->rain > 0.0 ? lerp(1.0, 0.3, frame->rain * saturate(1.5 - distance * 0.07)) : 1.0;
    images[frame->hdr][id.xy] = float4(applyVolume(frame, addVolumes(frame, applyFog(frame, color, direction, distance), frame->eye, direction, distance, dither), uv, distance), steady);
}
