static float sampleShadow(constant Frame& frame, depth2d_array<float> shadowMap, float2 pixel, int layer, float3 position, float3 normal) {
    float slope = 1.0 - saturate(dot(normal, float3(frame.light)));
    float3 moved = position + normal * (frame.cascadeTexels[layer] * (0.8 + 1.6 * slope));
    float3 clip = (frame.cascades[layer] * float4(moved, 1.0)).xyz;
    float3 spot = float3(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5, clip.z * 0.5 + 0.5);
    if (spot.z >= 1.0) return 1.0;
    if (SHADOW_TAPS == 1) return shadowMap.sample_compare(compared, spot.xy, layer, spot.z, level(0));
    float turn = hash21(pixel) * 6.2831853;
    float2 across = float2(cos(turn), sin(turn));
    float sum = 0.0;
    for (int i = 0; i < SHADOW_TAPS; i++) {
        float angle = float(i) * 2.3999632;
        float reach = sqrt((float(i) + 0.5) / float(SHADOW_TAPS)) * 1.8 * frame.shadowTexel;
        float2 step = float2(cos(angle), sin(angle)) * reach;
        step = float2(step.x * across.x - step.y * across.y, step.x * across.y + step.y * across.x);
        sum += shadowMap.sample_compare(compared, spot.xy + float2(step.x, -step.y), layer, spot.z, level(0));
    }
    return sum / float(SHADOW_TAPS);
}

static float sunVisibility(constant Frame& frame, depth2d_array<float> shadowMap, float2 pixel, float3 position, float3 normal, float depth) {
    int layer = CASCADES;
    for (int i = CASCADES - 1; i >= 0; i--) {
        if (depth < frame.splits[i]) layer = i;
    }
    if (layer == CASCADES) return 1.0;
    float shade = sampleShadow(frame, shadowMap, pixel, layer, position, normal);
    if (layer == CASCADES - 1) {
        shade = mix(shade, 1.0, ramp(frame.splits[layer] * 0.85, frame.splits[layer], depth));
    }
    return shade;
}

static float3 skyLight(constant Frame& frame, float3 normal) {
    return max(frame.ambient[0].rgb + frame.ambient[1].rgb * normal.x + frame.ambient[2].rgb * normal.y + frame.ambient[3].rgb * normal.z, 0.0);
}

static float3 lampLight(constant Frame& frame, constant Lamps& lamps, texture2d<uint, access::read> cellMap, float2 pixel, float3 position,
                        float3 normal, float depth, bool leafy) {
    float3 sum = float3(0.0);
    if (frame.night <= 0.0) return sum;
    uint2 tile = uint2(pixel / frame.size * float2(16.0, 9.0));
    uint slice = uint(clamp(int(log2(max(depth, 0.01)) * frame.cellScale + frame.cellBias), 0, 15));
    for (int layer = 0; layer < LAMP_LAYERS; layer++) {
        uint4 set = cellMap.read(uint2(tile.x + slice * 16, tile.y + uint(layer) * 9));
        for (int i = 0; i < 4; i++) {
            uint lamp = set[i];
            if (lamp >= 64u) return sum * frame.night;
            float4 place = lamps.places[lamp];
            float3 toward = place.xyz - position;
            float squared = max(dot(toward, toward), 0.05);
            float ratio = squared / (place.w * place.w);
            float window = saturate(1.0 - ratio * ratio);
            float facing = dot(normal, toward) / sqrt(squared);
            facing = leafy ? 0.35 + 0.65 * abs(facing) : saturate(facing);
            sum += lamps.colors[lamp].rgb * (facing * window * window / (squared + 0.3));
        }
    }
    return sum * frame.night;
}
