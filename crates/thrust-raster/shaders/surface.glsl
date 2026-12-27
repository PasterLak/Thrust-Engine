vec3 meadowTint(vec2 p) {
    float wide = fbm(p * 0.035 + 9.0) * 0.875;
    float fine = valueNoise(p * 0.45);
    vec3 green = mix(vec3(0.042, 0.066, 0.013), vec3(0.085, 0.1, 0.021), fine);
    vec3 color = mix(green, vec3(0.16, 0.12, 0.045), ramp(0.52, 0.72, wide + fine * 0.12) * 0.75);
    return mix(color, vec3(0.13, 0.045, 0.03), ramp(0.6, 0.75, fbm(p * 0.06 + 40.0) * 0.875) * 0.6);
}

vec3 bend(vec3 normal, vec3 worldPosition, vec2 uv) {
    vec2 xy = normalTexel(uv) * 2.0 - 1.0;
    vec3 stepX = dFdx(worldPosition);
    vec3 stepY = dFdy(worldPosition);
    vec2 uvX = dFdx(uv);
    vec2 uvY = dFdy(uv);
    vec3 a = cross(stepY, normal);
    vec3 b = cross(normal, stepX);
    vec3 tangent = a * uvX.x + b * uvY.x;
    vec3 bitangent = a * uvX.y + b * uvY.y;
    float most = max(dot(tangent, tangent), dot(bitangent, bitangent));
    if (most < 1e-20) return normal;
    float scale = inversesqrt(most) * sign(dot(cross(stepX, stepY), normal));
    float z = sqrt(saturate(1.0 - dot(xy, xy)));
    return normalize(tangent * (scale * xy.x) - bitangent * (scale * xy.y) + normal * z);
}

vec4 shadePit(vec3 position, vec3 normal, vec3 view, float away) {
    float depth = dot(position - frame.eye, frame.forward);
    float open = sunVisibility(position, normal, depth);
    vec3 key = frame.lightColor * saturate(dot(normal, frame.light));
    vec3 light = key * open + skyLight(normal) + lampLight(position, normal, depth, false);
    vec3 color = pitShade(position) * (frame.pitGlow > 0.0 ? vec3(frame.pitGlow) : light);
    if (frame.pitGlow > 0.0) {
        vec3 center = frame.pitCenter;
        float reach = ramp(7.0, 10.0, length(position.xz - center.xz));
        color += key * (ramp(0.3, 1.0, 1.0 - open) * reach * frame.shadowGlow);
    }
    return finishStudio(color, -view, away);
}

vec3 spread() {
    return vec3(1.0, 0.4, 0.22) * surface.scatter.x;
}

vec3 scattered(vec3 position, vec3 normal, vec3 view, float depth, float facing, float shade) {
    vec3 wide = spread();
    float inner = sunVisibility(position + frame.light * (0.25 * surface.scatter.x), normal, depth);
    vec3 open = mix(vec3(shade), vec3(max(shade, inner)), wide);
    vec3 wrapped = saturate((facing + wide) / ((1.0 + wide) * (1.0 + wide)));
    float through = pow(saturate(-dot(view, normalize(frame.light + normal * 0.35))), 3.0);
    vec3 behind = wide * (0.25 * saturate(0.3 - facing) + 1.2 * through);
    return frame.lightColor * (wrapped * open + behind * inner);
}

vec4 shadeSurface(vec2 surfaceUv, vec3 worldPosition, vec3 worldNormal, vec2 origin) {
    if (STUDIO && CUTOUT && (surface.flags & SHELL) != 0u && frontFacing) discard;
    vec2 uv = surfaceUv * surface.uvScale;
    if ((surface.flags & (BLENDED | TERRAIN)) != 0u) uv = worldPosition.zx * surface.uvScale + fract(frame.anchor.zx * surface.uvScale);
    vec4 base = albedoTexel(uv);
    vec3 toEye = frame.eye - worldPosition;
    float away = length(toEye);
    seenAway = away;
    vec3 view = toEye / away;
    vec3 smoothNormal = normalize(worldNormal);
    bool leafy = (surface.flags & LEAFY) != 0u;
    bool kept = STUDIO && (leafy || (surface.flags & PIT) != 0u);
    if (!kept && dot(smoothNormal, view) < 0.0) smoothNormal = -smoothNormal;
    vec3 normal = smoothNormal;
    if (NORMAL_MAP) normal = bend(smoothNormal, worldPosition, uv);
    vec3 along = vec3(0.0);
    if (LAYERED && surface.brushed != 0.0) along = groovesAlong(normal, worldPosition, surfaceUv);
    vec3 arm = armTexel(uv);
    if (CUTOUT && base.a < 0.5) discard;
    vec3 albedo = surface.tint * base.rgb;
    float occlusion = arm.x;
    float roughness = clamp(arm.y * surface.roughnessScale, 0.04, 1.0);
    float metal = arm.z * surface.metalScale;
    if ((surface.flags & GRASS) != 0u) {
        float dry = ramp(0.78, 1.0, surfaceUv.x);
        vec3 blade = mix(meadowTint(worldPosition.xz + frame.anchor.xz) * vec3(0.85, 1.0, 0.75), vec3(0.2, 0.155, 0.07), dry * 0.8);
        blade = mix(blade, blade * vec3(1.35, 1.2, 0.8), surfaceUv.y * surfaceUv.y * 0.7);
        albedo = blade * mix(0.35, 1.2, surfaceUv.y) * mix(0.65, 1.3, fract(surfaceUv.x * 7.0));
        normal = normalize(mix(smoothNormal, vec3(0.0, 1.0, 0.0), 0.6));
        roughness = 0.62;
        occlusion = mix(0.12, 1.0, surfaceUv.y);
    }
    if ((surface.flags & NEEDLES) != 0u) {
        albedo *= mix(0.7, 1.3, hash21(origin)) * mix(0.55, 1.35, surfaceUv.y);
        occlusion = mix(0.35, 1.0, surfaceUv.x);
    }
    if ((surface.flags & TINTED) != 0u) albedo *= mix(0.8, 1.2, hash21(origin));
#ifdef DRESSED
    Dress dress;
    dress.place = worldPosition + frame.anchor.xyz;
    dress.view = view;
    dress.uv = surfaceUv;
    dress.time = frame.time;
    dress.away = away;
    dress.normal = normal;
    dress.color = albedo;
    dress.glow = vec3(0.0);
    dress.roughness = roughness;
    dress.metal = metal;
    dress.shade = occlusion;
    dressSurface(dress);
    normal = normalize(dress.normal);
    albedo = max(dress.color, 0.0);
    roughness = clamp(dress.roughness, 0.04, 1.0);
    metal = saturate(dress.metal);
    occlusion = saturate(dress.shade);
#endif
    if ((surface.flags & WINDOW) != 0u) {
        albedo = vec3(0.02);
        roughness = 0.05;
        metal = 0.0;
    }
    if (STUDIO && (surface.flags & PIT) != 0u) return shadePit(worldPosition, smoothNormal, view, away);
    if (STUDIO && (surface.flags & GLOW) != 0u) return finishStudio(albedo * surface.emissive, -view, away);
    float open = saturate(smoothNormal.y * 1.5);
    float wet = frame.wetness * mix(0.4, 1.0, open);
    albedo *= mix(1.0, 0.7, wet);
    roughness *= mix(1.0, leafy ? 0.8 : 0.45, wet);
    float cover = frame.snow * ramp(0.35, 0.7, smoothNormal.y);
    albedo = mix(albedo, vec3(0.8, 0.83, 0.87), cover);
    roughness = mix(roughness, 0.85, cover);

    float depth = dot(-toEye, frame.forward);
    float shade = sunVisibility(worldPosition, smoothNormal, depth);
    float facing = dot(normal, frame.light);
#ifdef OCCLUSION
    occlusion *= contactShade(depth);
#endif
    float exposed = openness(worldPosition, smoothNormal);
    vec3 lamped = lampLight(worldPosition, normal, depth, leafy);
    vec3 indirect = indirectLight(worldPosition, smoothNormal, normal, exposed) + lamped;
    exposed = opened;
    vec3 direct = frame.lightColor * shade;
    vec3 color;
    if (leafy) {
        float back = saturate(0.35 - facing * 0.65);
        float toward = pow(saturate(dot(-view, frame.light)), 5.0);
        vec3 through = saturate(albedo * vec3(1.55, 1.7, 0.7) + albedo.g * vec3(0.12, 0.1, 0.0));
        color = albedo * (direct * saturate(facing * 0.8 + 0.2) + indirect * occlusion);
        if (!STUDIO) color += direct * through * (back * (0.35 + 1.5 * toward));
    } else if (!STUDIO && surface.scatter.x > 0.0) {
        color = albedo * (1.0 - metal) * (scattered(worldPosition, smoothNormal, view, depth, facing, shade) + indirect * mix(vec3(occlusion), vec3(1.0), spread() * 0.5));
    } else {
        color = albedo * (1.0 - metal) * (direct * saturate(facing) + indirect * occlusion);
    }
    vec3 f0 = mix(vec3(0.04), albedo, metal);
    float nv = saturate(dot(normal, view));
    float bare = 1.0 - cover;
    if (LAYERED && surface.sheen > 0.0) {
        vec3 tint = sheenTint(albedo) * bare;
        float share = sheenShare(nv);
        color *= 1.0 - max(tint.r, max(tint.g, tint.b)) * share;
        color += tint * (direct * saturate(facing) * sheenShape(normal, view, frame.light) + indirect * occlusion * share);
    }
    vec3 ground = vec3(0.10, 0.11, 0.07) * (frame.lightColor * max(frame.light.y, 0.0) + frame.ambient[0].rgb);
    vec3 turned = reflect(-view, normal);
    turnSpread = length(fwidth(turned));
    vec3 reflected = vec3(0.0);
    if (LAYERED && surface.brushed != 0.0) {
        vec2 widths = groovedWidths(roughness, abs(surface.brushed) * 0.95 * bare);
        color += groovedSpecular(normal, along, view, frame.light, f0, widths) * direct;
        reflected = mix(bounced, groovedAround(normal, along, view, widths, ground), exposed);
        roughness = sqrt(widths.y);
    } else {
        if (!leafy) color += keySpecular(normal, view, frame.light, f0, roughness) * direct;
        if (leafy) {
            if (!STUDIO) reflected = mix(bounced, around(turned, roughness, ground), exposed);
        } else {
            reflected = surroundings(worldPosition, turned, roughness, ground, exposed);
            reflected = mirrored(worldPosition, normal, roughness, reflected);
        }
    }
    color += reflected * environmentScale(f0, roughness, nv) * occlusion;
    if (LAYERED && surface.coat > 0.0) {
        float over = coatShare(nv) * bare;
        color = color * (1.0 - over) + keySpecular(normal, view, frame.light, vec3(0.04), 0.05) * direct * (surface.coat * bare);
        color += surroundings(worldPosition, turned, 0.05, ground, exposed) * (over * occlusion);
    }
    if ((surface.flags & GLOW) != 0u) color = albedo * surface.emissive;
#ifdef DRESSED
    color += dress.glow;
#endif
    if ((surface.flags & LIGHT) != 0u) color = albedo * surface.emissive;
    if ((surface.flags & LAMP) != 0u) color += vec3(1.0, 0.68, 0.36) * surface.emissive * frame.night;
    if (STUDIO) return finishStudio(addHaze(color, worldPosition.y), -view, away);
    return finish(applyFog(color, -view, away, frame.eye.y), 1.0);
}
