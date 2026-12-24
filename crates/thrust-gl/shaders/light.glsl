uniform sampler2DArrayShadow shadowMap;
uniform usampler2D cellMap;

layout(std140) uniform Lamps {
    vec4 lampPlaces[64];
    vec4 lampColors[64];
};

float sampleShadow(int layer, vec3 position, vec3 normal) {
    float slope = 1.0 - clamp(dot(normal, light), 0.0, 1.0);
    vec3 moved = position + normal * (cascadeTexels[layer] * (0.8 + 1.6 * slope));
    vec3 spot = (cascades[layer] * vec4(moved, 1.0)).xyz * 0.5 + 0.5;
    if (spot.z >= 1.0) return 1.0;
#if SHADOW_TAPS == 1
    return texture(shadowMap, vec4(spot.xy, float(layer), spot.z));
#else
    float turn = hash21(gl_FragCoord.xy) * 6.2831853;
    vec2 across = vec2(cos(turn), sin(turn));
    float sum = 0.0;
    for (int i = 0; i < SHADOW_TAPS; i++) {
        float angle = float(i) * 2.3999632;
        float reach = sqrt((float(i) + 0.5) / float(SHADOW_TAPS)) * 1.8 * shadowTexel;
        vec2 step = vec2(cos(angle), sin(angle)) * reach;
        step = vec2(step.x * across.x - step.y * across.y, step.x * across.y + step.y * across.x);
        sum += texture(shadowMap, vec4(spot.xy + step, float(layer), spot.z));
    }
    return sum / float(SHADOW_TAPS);
#endif
}

float sunVisibility(vec3 position, vec3 normal, float depth) {
    int layer = CASCADES;
    for (int i = CASCADES - 1; i >= 0; i--) {
        if (depth < splits[i]) layer = i;
    }
    if (layer == CASCADES) return 1.0;
    float shade = sampleShadow(layer, position, normal);
    if (layer == CASCADES - 1) {
        shade = mix(shade, 1.0, smoothstep(splits[layer] * 0.85, splits[layer], depth));
    }
    return shade;
}

vec3 skyLight(vec3 normal) {
    return max(ambient[0].rgb + ambient[1].rgb * normal.x + ambient[2].rgb * normal.y + ambient[3].rgb * normal.z, 0.0);
}

vec3 lampLight(vec3 position, vec3 normal, float depth, bool leafy) {
    vec3 sum = vec3(0.0);
    if (night <= 0.0) return sum;
    ivec2 tile = ivec2(gl_FragCoord.xy / size * vec2(16.0, 9.0));
    int slice = clamp(int(log2(max(depth, 0.01)) * cellScale + cellBias), 0, 15);
    for (int layer = 0; layer < LAMP_LAYERS; layer++) {
        uvec4 set = texelFetch(cellMap, ivec2(tile.x + slice * 16, tile.y + layer * 9), 0);
        for (int i = 0; i < 4; i++) {
            uint lamp = set[i];
            if (lamp == 255u) return sum * night;
            vec4 place = lampPlaces[lamp];
            vec3 toward = place.xyz - position;
            float squared = max(dot(toward, toward), 0.05);
            float ratio = squared / (place.w * place.w);
            float window = clamp(1.0 - ratio * ratio, 0.0, 1.0);
            float facing = dot(normal, toward) / sqrt(squared);
            facing = leafy ? 0.35 + 0.65 * abs(facing) : clamp(facing, 0.0, 1.0);
            sum += lampColors[lamp].rgb * (facing * window * window / (squared + 0.3));
        }
    }
    return sum * night;
}
