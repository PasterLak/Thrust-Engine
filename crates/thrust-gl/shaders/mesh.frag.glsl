layout(std140) uniform Surface {
    vec3 tint;
    float emissive;
    float roughnessScale;
    float metalScale;
    float uvScale;
    float cutoff;
    uint flags;
};

uniform sampler2D albedoMap;
uniform sampler2D armMap;
#ifdef NORMAL_MAP
uniform sampler2D normalMap;
#endif

in vec2 surfaceUv;
in vec3 worldPosition;
in vec3 worldNormal;
flat in vec2 origin;

out vec4 picture;

vec3 meadowTint(vec2 p) {
    float wide = fbm(p * 0.035 + 9.0) * 0.875;
    float fine = valueNoise(p * 0.45);
    vec3 green = mix(vec3(0.042, 0.066, 0.013), vec3(0.085, 0.1, 0.021), fine);
    vec3 color = mix(green, vec3(0.16, 0.12, 0.045), smoothstep(0.52, 0.72, wide + fine * 0.12) * 0.75);
    return mix(color, vec3(0.13, 0.045, 0.03), smoothstep(0.6, 0.75, fbm(p * 0.06 + 40.0) * 0.875) * 0.6);
}

#ifdef NORMAL_MAP
vec3 bend(vec3 normal, vec2 uv) {
    vec2 xy = texture(normalMap, uv).rg * 2.0 - 1.0;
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
    float z = sqrt(clamp(1.0 - dot(xy, xy), 0.0, 1.0));
    return normalize(tangent * (scale * xy.x) - bitangent * (scale * xy.y) + normal * z);
}
#endif

void main() {
    vec2 uv = surfaceUv * uvScale;
    if ((flags & (BLENDED | TERRAIN)) != 0u) uv = worldPosition.zx * uvScale;
    vec4 base = texture(albedoMap, uv);
#ifdef CUTOUT
    if (base.a < 0.5) discard;
#endif
    vec3 toEye = eye - worldPosition;
    float away = length(toEye);
    vec3 view = toEye / away;
    vec3 smoothNormal = normalize(worldNormal);
    if (dot(smoothNormal, view) < 0.0) smoothNormal = -smoothNormal;
    vec3 normal = smoothNormal;
#ifdef NORMAL_MAP
    normal = bend(smoothNormal, uv);
#endif
    vec3 arm = texture(armMap, uv).rgb;
    vec3 albedo = tint * base.rgb;
    float occlusion = arm.x;
    float roughness = clamp(arm.y * roughnessScale, 0.04, 1.0);
    float metal = arm.z * metalScale;
    bool leafy = (flags & LEAFY) != 0u;
    if ((flags & GRASS) != 0u) {
        float dry = smoothstep(0.78, 1.0, surfaceUv.x);
        vec3 blade = mix(meadowTint(worldPosition.xz) * vec3(0.85, 1.0, 0.75), vec3(0.2, 0.155, 0.07), dry * 0.8);
        blade = mix(blade, blade * vec3(1.35, 1.2, 0.8), surfaceUv.y * surfaceUv.y * 0.7);
        albedo = blade * mix(0.35, 1.2, surfaceUv.y) * mix(0.65, 1.3, fract(surfaceUv.x * 7.0));
        normal = normalize(mix(smoothNormal, vec3(0.0, 1.0, 0.0), 0.6));
        roughness = 0.62;
        occlusion = mix(0.12, 1.0, surfaceUv.y);
    }
    if ((flags & NEEDLES) != 0u) {
        albedo *= mix(0.7, 1.3, hash21(origin)) * mix(0.55, 1.35, surfaceUv.y);
        occlusion = mix(0.35, 1.0, surfaceUv.x);
    }
    if ((flags & TINTED) != 0u) albedo *= mix(0.8, 1.2, hash21(origin));
    if ((flags & WINDOW) != 0u) {
        albedo = vec3(0.02);
        roughness = 0.05;
        metal = 0.0;
    }
    float open = clamp(smoothNormal.y * 1.5, 0.0, 1.0);
    float wet = wetness * mix(0.4, 1.0, open);
    albedo *= mix(1.0, 0.7, wet);
    roughness *= mix(1.0, leafy ? 0.8 : 0.45, wet);
    float cover = snow * smoothstep(0.35, 0.7, smoothNormal.y);
    albedo = mix(albedo, vec3(0.8, 0.83, 0.87), cover);
    roughness = mix(roughness, 0.85, cover);

    float depth = dot(-toEye, forward);
    float shade = sunVisibility(worldPosition, smoothNormal, depth);
    float facing = dot(normal, light);
    vec3 indirect = skyLight(normal) + lampLight(worldPosition, normal, depth, leafy);
    vec3 direct = lightColor * shade;
    vec3 color;
    if (leafy) {
        float back = clamp(0.35 - facing * 0.65, 0.0, 1.0);
        float toward = pow(clamp(dot(-view, light), 0.0, 1.0), 5.0);
        vec3 through = clamp(albedo * vec3(1.55, 1.7, 0.7) + albedo.g * vec3(0.12, 0.1, 0.0), 0.0, 1.0);
        color = albedo * (direct * clamp(facing * 0.8 + 0.2, 0.0, 1.0) + indirect * occlusion);
        color += direct * through * (back * (0.35 + 1.5 * toward));
    } else {
        color = albedo * (1.0 - metal) * (direct * clamp(facing, 0.0, 1.0) + indirect * occlusion);
    }
    vec3 f0 = mix(vec3(0.04), albedo, metal);
    if (!leafy) color += keySpecular(normal, view, light, f0, roughness) * direct;
    vec3 mirrored = reflect(-view, normal);
    vec3 scale = environmentScale(f0, roughness, clamp(dot(normal, view), 0.0, 1.0));
    vec3 ground = vec3(0.10, 0.11, 0.07) * (lightColor * max(light.y, 0.0) + ambient[0].rgb);
    vec3 around = skyRadiance(vec3(mirrored.x, max(mirrored.y, 0.0), mirrored.z), roughness * 5.0);
    around = mix(around, ground, smoothstep(0.0, 0.15 + roughness, -mirrored.y));
    color += around * scale * occlusion;
    if ((flags & GLOW) != 0u) color = albedo * emissive;
    if ((flags & LAMP) != 0u) color += vec3(1.0, 0.68, 0.36) * emissive * night;
    picture = finish(applyFog(color, -view, away, eye.y), 1.0);
}
