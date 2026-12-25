float sampleShadow(int layer, vec3 position, vec3 normal) {
    float slope = 1.0 - saturate(dot(normal, frame.light));
    vec3 moved = position + normal * (frame.cascadeTexels[layer] * (0.8 + 1.6 * slope));
    vec3 spot = (frame.cascades[layer] * vec4(moved, 1.0)).xyz * 0.5 + 0.5;
    if (spot.z >= 1.0) return 1.0;
    if (SHADOW_TAPS == 1) return shadowTexel(layer, spot);
    float turn = hash21(pixel) * 6.2831853;
    vec2 across = vec2(cos(turn), sin(turn));
    float sum = 0.0;
    for (int i = 0; i < SHADOW_TAPS; i++) {
        float angle = float(i) * 2.3999632;
        float reach = sqrt((float(i) + 0.5) / float(SHADOW_TAPS)) * 1.8 * frame.shadowTexel;
        vec2 offset = vec2(cos(angle), sin(angle)) * reach;
        offset = vec2(offset.x * across.x - offset.y * across.y, offset.x * across.y + offset.y * across.x);
        sum += shadowTexel(layer, vec3(spot.xy + offset, spot.z));
    }
    return sum / float(SHADOW_TAPS);
}

float sunVisibility(vec3 position, vec3 normal, float depth) {
    int layer = CASCADES;
    for (int i = CASCADES - 1; i >= 0; i--) {
        if (depth < frame.splits[i]) layer = i;
    }
    if (layer == CASCADES) return 1.0;
    float shade = sampleShadow(layer, position, normal);
    if (layer == CASCADES - 1) {
        shade = mix(shade, 1.0, ramp(frame.splits[layer] * 0.85, frame.splits[layer], depth));
    }
    return shade;
}

vec3 skyLight(vec3 normal) {
    if (STUDIO) return frame.studioAmbient;
    return max(frame.ambient[0].rgb + frame.ambient[1].rgb * normal.x + frame.ambient[2].rgb * normal.y + frame.ambient[3].rgb * normal.z, 0.0);
}

vec3 bounced;

float coverAt(vec2 cell, float height) {
    if (cell.x < 0.0 || cell.y < 0.0 || cell.x >= frame.shelterSize.y || cell.y >= frame.shelterSize.z) return 0.0;
    vec4 code = shelterTexel(ivec2(cell)) * 255.0;
    float steps = code.x + code.y * 256.0;
    if (steps < 0.5) return 0.0;
    return ramp(-0.1, 0.0, frame.shelterPlace.w + steps * frame.shelterSize.x - height);
}

float openness(vec3 position, vec3 normal) {
    if (!SHELTER || frame.shelterSize.y < 1.0) return 1.0;
    vec2 spot = (position.xz - frame.shelterPlace.xy) * frame.shelterPlace.z + normal.xz;
    float height = position.y + normal.y * 0.2;
    vec2 corner = floor(spot);
    vec2 part = spot - corner - 0.5;
    vec2 before = 0.5 * (0.5 - part) * (0.5 - part);
    vec2 middle = 0.75 - part * part;
    vec2 after = 0.5 * (0.5 + part) * (0.5 + part);
    float covered = 0.0;
    for (int z = -1; z <= 1; z++) {
        float along = z < 0 ? before.y : (z == 0 ? middle.y : after.y);
        for (int x = -1; x <= 1; x++) {
            float across = x < 0 ? before.x : (x == 0 ? middle.x : after.x);
            covered += along * across * coverAt(corner + vec2(float(x), float(z)), height);
        }
    }
    return saturate(1.0 - covered * 2.0);
}

vec3 lampLight(vec3 position, vec3 normal, float depth, bool leafy) {
    vec3 sum = vec3(0.0);
    bounced = frame.ambient[0].rgb * 0.02;
    if (frame.lampCount <= 0.0) return sum;
    ivec2 tile = ivec2(pixel / frame.size * vec2(16.0, 9.0));
    int slice = clamp(int(log2(max(depth, 0.01)) * frame.cellScale + frame.cellBias), 0, 15);
    for (int layer = 0; layer < LAMP_LAYERS; layer++) {
        uvec4 set = cellTexel(ivec2(tile.x + slice * 16, tile.y + layer * 9));
        for (int i = 0; i < 4; i++) {
            uint lamp = set[i];
            if (lamp >= 64u) return sum;
            vec4 place = lamps.places[lamp];
            vec3 toward = place.xyz - position;
            float squared = max(dot(toward, toward), 0.05);
            float ratio = squared / (place.w * place.w);
            float window = saturate(1.0 - ratio * ratio);
            float facing = dot(normal, toward) / sqrt(squared);
            facing = leafy ? 0.35 + 0.65 * abs(facing) : saturate(facing);
            vec4 cone = lamps.cones[lamp];
            float beam = saturate((-dot(cone.xyz, toward) / sqrt(squared) - cone.w) * lamps.colors[lamp].w);
            bounced += lamps.colors[lamp].rgb * (window * window * 0.12 / (squared + 1.5));
            sum += lamps.colors[lamp].rgb * (beam * facing * window * window / (squared + 0.3));
        }
    }
    return sum;
}
