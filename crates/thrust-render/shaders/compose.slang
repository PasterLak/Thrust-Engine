#include "kept_light.slang"
#include "reflectance.slang"
#include "glass_common.slang"
#include "skin_light.slang"
#include "layers.slang"
#include "hair_lamps.slang"
#include "eye.slang"

static const int GROOVE_TAPS = 6;

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    float3 eye = primaryOrigin(frame, uv);
    if (isHidden(frame, uv)) {
        images[frame->hdr][id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    Random grain = Random(id.xy, frame->index, 31);
    float dither = grain.next();
    if (distance >= FAR) {
        writeGuides(frame, id.xy, float3(0.5), float3(0.0), float3(0.0), 0.0, UNREACHED);
        float3 sky = applyVolume(frame, addVolumes(frame, applyFog(frame, celestial(frame, direction, true), direction, distance), eye, direction, distance, dither, frame->volumeCount), uv, FOG_FAR);
        if (STUDIO) sky = finishStudio(frame, sky, direction, 1e9);
        images[frame->hdr][id.xy] = float4(sky, 1.0);
        return;
    }
    float4 normals = images[frame->normals][id.xy];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    float4 packed = images[frame->albedo][id.xy];
    float4 material = images[frame->material][id.xy];
    if (has(FLAG_GLASS, FLAG_GLASS) && abs(material.z - GLASS_KIND) < 0.005) {
        writeGuides(frame, id.xy, float3(0.5), float3(0.0), shading, packed.a, UNREACHED);
        images[frame->hdr][id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    float4 light = images[push.source][id.xy];
    float3 albedo = packed.rgb * packed.rgb;
    float roughness = packed.a;
    bool skin = isSkin(material.z);
    Layers layers = {};
    Grooves grooves = {};
    float metal = skin ? 0.0 : material.x;
    if (!has(FLAG_LAYERED, FLAG_LAYERED)) {
        layers = {};
    } else if (abs(material.z - COAT_KIND) < 0.005) {
        float2 parts = unpackCoat(material.x);
        metal = parts.x;
        layers.coat = parts.y;
    } else if (abs(material.z - SHEEN_KIND) < 0.005) {
        metal = 0.0;
        layers.sheen = material.x;
    } else if (abs(material.z - BRUSHED_METAL_KIND) < 0.005 || abs(material.z - BRUSHED_KIND) < 0.005) {
        metal = material.z < 0.05 ? 1.0 : 0.0;
        grooves = unpackGrooves(shading, material.x);
    }
    bool hair = isHair(material.z);
    float3 strand = float3(0.0);
    if (hair) {
        metal = 0.0;
        strand = unpackStrand(shading, material.x);
    }
    bool eyeball = isEye(material.z);
    if (eyeball) metal = 0.0;
    float mirrored = skin ? material.y : 1.0;
    float glow = skin ? 0.0 : material.y * material.y * 16.0;
    bool water = material.z > 0.75;
    bool foliage = material.z > 0.25 && !water;
    float3 position = eye + direction * distance;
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
    float3 surroundings = light.rgb;
    if (!STUDIO && finished(FINISH_GILDED, FINISH_GILDED) && abs(material.z - GILDED_KIND) < 0.02) {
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
    if (hair) direct = float3(0.0);
    float3 arrived = direct + light.rgb;
    if (skin || eyeball) arrived = scatteredLight(frame, push.source, id.xy, position, normal, distance, material.x, material.z, arrived, grain);
    if (eyeball) shading = normal;
    float3 color = skin || eyeball ? albedo * arrived * material.w : albedo * (1.0 - metal) * (direct + light.rgb * material.w);

    if (skin && lampsLit(frame)) color += lampGloss(frame, position, shading, view, roughness, light.rgb) * mirrored;
    float3 f0 = lerp(float3(water ? 0.022 : skin ? SKIN_MIRROR * mirrored : eyeball ? EYE_MIRROR : 0.04), albedo, metal);
    float nv = saturate(dot(shading, view));
    float over = coatShare(layers.coat, nv);
    if (layers.sheen > 0.0) {
        float3 tint = sheenTint(layers.sheen, seen);
        float share = sheenShare(nv);
        color *= 1.0 - max(tint.r, max(tint.g, tint.b)) * share;
        color += tint * (frame->lightColor * light.a * facing * sheenShape(shading, view, key) + light.rgb * material.w * share);
    }
    if (hair) {
        color += hairLight(strand, shading, view, key, albedo, roughness) * frame->lightColor * light.a;
        if (lampsLit(frame)) color += hairGloss(frame, position, strand, shading, view, albedo, roughness, light.rgb);
    } else if (grooves.strength > 0.0) {
        float3 fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, normalize(view + key))), 5.0);
        color += groovedShine(grooves, shading, view, key, roughness) * fresnel * frame->lightColor * light.a;
    } else if (!foliage) {
        color += keySpecular(shading, view, key, f0, roughness) * frame->lightColor * light.a;
    }
    if (layers.coat > 0.0) color = color * (1.0 - over) + layers.coat * coatShine(shading, view, key) * frame->lightColor * light.a;
    if (!STUDIO && abs(material.z - SNOW_KIND) < 0.02 && light.a > 0.0) {
        color += snowGlitter(frame, position, shading, view, distance * pixelCone(frame, distance, frame->size.y)) * frame->lightColor * light.a;
    }
    float3 scale = hair ? float3(0.0) : environmentScale(f0, roughness, nv) * (1.0 - over);
    bool gathered = reconstructs(frame);
    float3 facet = shading;
    if (gathered && !water && roughness > 0.08 && layers.coat <= 0.0) {
        Random random = Random(id.xy, frame->index, 5);
        facet = grooves.strength > 0.0 ? groovedNormal(grooves, shading, roughness, random.next2()) : glossyNormal(shading, roughness, random.next2());
    }
    float3 mirror = reflect(direction, facet);
    if (dot(mirror, normal) < 0.01) mirror = normalize(mirror + normal * (0.01 - dot(mirror, normal)));
    float openness = saturate(luminance(light.rgb) / max(luminance(skyAmbient(frame, shading)), 1e-5));
    float3 ground = STUDIO ? float3(0.0) : groundLight(frame, shading, surroundings);
    float3 above = float3(0.0);
    float low = 0.0;
    if (grooves.strength > 0.0 && !gathered) {
        float2 widths = groovedWidths(roughness, grooves.strength);
        float narrow = sqrt(widths.x);
        [loop]
        for (int i = 0; i < GROOVE_TAPS; i++) {
            float place = ((float(i) + dither) / float(GROOVE_TAPS) * 2.0 - 1.0) * 0.96;
            float3 bent = normalize(shading + grooves.across * (widths.y * place / sqrt(1.0 - place * place)));
            float3 toward = reflect(direction, bent);
            above += skyRadiance(frame, toward, 2.0 + narrow * 5.0) * (1.0 / float(GROOVE_TAPS));
            low += groundShare(shading, toward, narrow) * (1.0 / float(GROOVE_TAPS));
        }
        roughness = sqrt(widths.y);
    } else {
        above = skyRadiance(frame, mirror, 2.0 + roughness * 5.0);
        low = groundShare(shading, mirror, roughness);
    }
    float3 reflected = (!QUIET && frame->steadyLamps > 0 ? light.rgb * min(1.0, luminance(above) / max(luminance(light.rgb), 1e-6)) : above * min(openness, 1.0)) * material.w;
    if (!STUDIO && !foliage) reflected = lerp(reflected, ground * material.w, low);
    float sharp = gathered ? 1.0 - smoothstep(0.34, 0.52, roughness) : 1.0 - smoothstep(0.16, 0.34, roughness);
    float3 coated = reflected;
    float glossy = layers.coat > 0.0 ? COAT_ROUGHNESS : roughness;
    if (max(sharp, layers.coat) > 0.0 && !foliage && ((frame->features & USE_REFLECTIONS) != 0 || water)) {
        float3 origin = offsetOrigin(position, normal, distance);
        float3 clear = float3(1.0);
        float past;
        Hit hit = traceClear(frame, origin, mirror, 500.0, visibleMask(frame), 0.0015 + glossy * 0.05, clear, past);
        float3 traced;
        if (hit.valid) {
            reach = hit.distance + past;
            startNotes(frame, id.xy);
            Surface surface = resolveSurface(frame, hit, origin, mirror, 0.0015 + glossy * 0.05, true);
            sendNote(frame, id.xy);
            bool known;
            Random lampNoise = Random(id.xy, frame->index, 41);
            bool indoors = !QUIET && frame->steadyLamps > 0;
            float3 around = cachedIndirect(frame, surface, known);
            if (indoors && !known) around = frame->keptLight != nullptr ? keptLight(frame, surface, renewsLight(frame, id.xy), lampNoise) : bounceLight(frame, surface, lampNoise, known);
            traced = shadeSecondary(frame, surface, around);
            if (!indoors || !known) traced += indoors ? seenLamps(frame, surface, surface.shading, 3, lampNoise) : secondLamps(frame, surface, surface.shading, 1.0, lampNoise);
            traced = applyFog(frame, traced, mirror, reach);
        } else {
            traced = rainbowOver(frame, celestial(frame, mirror, false), mirror, FAR);
        }
        Drifting drifting = particlesAlong(frame, offsetOrigin(position, normal, distance), mirror, hit.valid ? reach : 500.0, true);
        traced = clear * drifting.open * addVolumes(frame, traced, position, mirror, hit.valid ? reach : FAR, dither, frame->plumeCount) + drifting.light;
        reflected = lerp(reflected, traced, sharp);
        coated = traced;
    }
    if (eyeball && lampsLit(frame)) reflected += panelsSeen(frame, position, position, mirror, min(reach, FAR)) * (material.x > 0.0 ? 0.014 : 1.0);
    color += reflected * scale + coated * over;
    writeGuides(frame, id.xy, seen, scale + over, shading, roughness, reach);
    if (STUDIO) color = finishStudio(frame, addHaze(frame, color, position.y), direction, distance);
    float steady = water && frame->rain > 0.0 ? lerp(1.0, 0.3, frame->rain * saturate(1.5 - distance * 0.07)) : 1.0;
    images[frame->hdr][id.xy] = float4(applyVolume(frame, addVolumes(frame, applyFog(frame, color, direction, distance), eye, direction, distance, dither, frame->volumeCount), uv, distance), steady);
}
