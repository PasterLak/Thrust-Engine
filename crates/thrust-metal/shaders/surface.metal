static float3 meadowTint(float2 p) {
    float wide = fbm(p * 0.035 + 9.0) * 0.875;
    float fine = valueNoise(p * 0.45);
    float3 green = mix(float3(0.042, 0.066, 0.013), float3(0.085, 0.1, 0.021), fine);
    float3 color = mix(green, float3(0.16, 0.12, 0.045), ramp(0.52, 0.72, wide + fine * 0.12) * 0.75);
    return mix(color, float3(0.13, 0.045, 0.03), ramp(0.6, 0.75, fbm(p * 0.06 + 40.0) * 0.875) * 0.6);
}

static float3 bend(float3 normal, float3 world, float2 uv, float2 mapped) {
    float2 xy = mapped * 2.0 - 1.0;
    float3 stepX = dfdx(world);
    float3 stepY = dfdy(world);
    float2 uvX = dfdx(uv);
    float2 uvY = dfdy(uv);
    float3 a = cross(stepY, normal);
    float3 b = cross(normal, stepX);
    float3 tangent = a * uvX.x + b * uvY.x;
    float3 bitangent = a * uvX.y + b * uvY.y;
    float most = max(dot(tangent, tangent), dot(bitangent, bitangent));
    if (most < 1e-20) return normal;
    float scale = rsqrt(most) * sign(dot(cross(stepX, stepY), normal));
    float z = sqrt(saturate(1.0 - dot(xy, xy)));
    return normalize(tangent * (scale * xy.x) - bitangent * (scale * xy.y) + normal * z);
}

fragment void shadow_fragment(ShadowOut in [[stage_in]], constant Surface& surface [[buffer(6)]],
                              texture2d<float> albedoMap [[texture(0)]], sampler repeated [[sampler(0)]]) {
    if (albedoMap.sample(repeated, in.uv * surface.uvScale).a < 0.5) discard_fragment();
}

fragment float4 surface_fragment(MeshOut in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Surface& surface [[buffer(6)]],
                                 constant Lamps& lamps [[buffer(7)]], texture2d<float> albedoMap [[texture(0)]],
                                 texture2d<float> armMap [[texture(1)]], texture2d<float> normalMap [[texture(2), function_constant(NORMAL_MAP)]],
                                 texture2d<float> skyMap [[texture(3)]], depth2d_array<float> shadowMap [[texture(4)]],
                                 texture2d<uint, access::read> cellMap [[texture(5)]], sampler repeated [[sampler(0)]]) {
    uint flags = surface.flags;
    float2 pixel = upward(frame, in.position);
    float2 uv = in.uv * surface.uvScale;
    if ((flags & (BLENDED | TERRAIN)) != 0u) uv = in.world.zx * surface.uvScale;
    float4 base = albedoMap.sample(repeated, uv);
    float3 arm = armMap.sample(repeated, uv).rgb;
    float3 light = frame.light;
    float3 lightColor = frame.lightColor;
    float3 toEye = float3(frame.eye) - in.world;
    float away = length(toEye);
    float3 view = toEye / away;
    float3 smoothNormal = normalize(in.normal);
    if (dot(smoothNormal, view) < 0.0) smoothNormal = -smoothNormal;
    float3 normal = smoothNormal;
    if (NORMAL_MAP) normal = bend(smoothNormal, in.world, uv, normalMap.sample(repeated, uv).rg);
    if (CUTOUT && base.a < 0.5) discard_fragment();
    float3 albedo = float3(surface.tint) * base.rgb;
    float occlusion = arm.x;
    float roughness = clamp(arm.y * surface.roughness, 0.04, 1.0);
    float metal = arm.z * surface.metal;
    bool leafy = (flags & LEAFY) != 0u;
    if ((flags & GRASS) != 0u) {
        float dry = ramp(0.78, 1.0, in.uv.x);
        float3 blade = mix(meadowTint(in.world.xz) * float3(0.85, 1.0, 0.75), float3(0.2, 0.155, 0.07), dry * 0.8);
        blade = mix(blade, blade * float3(1.35, 1.2, 0.8), in.uv.y * in.uv.y * 0.7);
        albedo = blade * mix(0.35, 1.2, in.uv.y) * mix(0.65, 1.3, fract(in.uv.x * 7.0));
        normal = normalize(mix(smoothNormal, float3(0.0, 1.0, 0.0), 0.6));
        roughness = 0.62;
        occlusion = mix(0.12, 1.0, in.uv.y);
    }
    if ((flags & NEEDLES) != 0u) {
        albedo *= mix(0.7, 1.3, hash21(in.origin)) * mix(0.55, 1.35, in.uv.y);
        occlusion = mix(0.35, 1.0, in.uv.x);
    }
    if ((flags & TINTED) != 0u) albedo *= mix(0.8, 1.2, hash21(in.origin));
    if ((flags & WINDOW) != 0u) {
        albedo = float3(0.02);
        roughness = 0.05;
        metal = 0.0;
    }
    float open = saturate(smoothNormal.y * 1.5);
    float wet = frame.wetness * mix(0.4, 1.0, open);
    albedo *= mix(1.0, 0.7, wet);
    roughness *= mix(1.0, leafy ? 0.8 : 0.45, wet);
    float cover = frame.snow * ramp(0.35, 0.7, smoothNormal.y);
    albedo = mix(albedo, float3(0.8, 0.83, 0.87), cover);
    roughness = mix(roughness, 0.85, cover);

    float depth = dot(-toEye, float3(frame.forward));
    float shade = sunVisibility(frame, shadowMap, pixel, in.world, smoothNormal, depth);
    float facing = dot(normal, light);
    float3 indirect = skyLight(frame, normal) + lampLight(frame, lamps, cellMap, pixel, in.world, normal, depth, leafy);
    float3 direct = lightColor * shade;
    float3 color;
    if (leafy) {
        float back = saturate(0.35 - facing * 0.65);
        float toward = pow(saturate(dot(-view, light)), 5.0);
        float3 through = saturate(albedo * float3(1.55, 1.7, 0.7) + albedo.g * float3(0.12, 0.1, 0.0));
        color = albedo * (direct * saturate(facing * 0.8 + 0.2) + indirect * occlusion);
        color += direct * through * (back * (0.35 + 1.5 * toward));
    } else {
        color = albedo * (1.0 - metal) * (direct * saturate(facing) + indirect * occlusion);
    }
    float3 f0 = mix(float3(0.04), albedo, metal);
    if (!leafy) color += keySpecular(normal, view, light, f0, roughness) * direct;
    float3 mirrored = reflect(-view, normal);
    float3 scale = environmentScale(f0, roughness, saturate(dot(normal, view)));
    float3 ground = float3(0.10, 0.11, 0.07) * (lightColor * max(light.y, 0.0) + frame.ambient[0].rgb);
    float3 around = skyRadiance(skyMap, float3(mirrored.x, max(mirrored.y, 0.0), mirrored.z), roughness * 5.0);
    around = mix(around, ground, ramp(0.0, 0.15 + roughness, -mirrored.y));
    color += around * scale * occlusion;
    if ((flags & GLOW) != 0u) color = albedo * surface.emissive;
    if ((flags & LAMP) != 0u) color += float3(1.0, 0.68, 0.36) * surface.emissive * frame.night;
    return finish(frame, pixel, applyFog(frame, skyMap, color, -view, away), 1.0);
}
