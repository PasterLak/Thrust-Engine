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

float farVisibility(vec3 position, vec3 normal) {
#ifdef FAR_SHADE
    if (frame.farShadeInfo.y > 0.0) {
        float slope = 1.0 - saturate(dot(normal, frame.light));
        vec3 moved = position + (normal * (0.6 + 2.0 * slope) + frame.light * 0.6) * frame.farShadeInfo.x;
        vec3 spot = (frame.farShade * vec4(moved, 1.0)).xyz;
        vec2 reach = abs(spot.xy);
        float edge = max(reach.x, reach.y);
        if (edge < 1.0 && spot.z < 1.0) {
            spot = spot * 0.5 + 0.5;
            float sum = 0.0;
            for (int i = 0; i < 4; i++) {
                vec2 side = vec2(i < 2 ? -0.75 : 0.75, (i & 1) == 0 ? -0.75 : 0.75);
                sum += farShadeTexel(vec3(spot.xy + side * FAR_SHADE, spot.z));
            }
            return mix(sum * 0.25, 1.0, ramp(0.85, 1.0, edge));
        }
    }
#endif
    return 1.0;
}

float nearVisibility(vec3 position, vec3 normal, float depth) {
    if (frame.passing.x > 0.0) {
        for (int i = 0; i < CASCADES; i++) {
            vec3 spot = (frame.cascades[i] * vec4(position, 1.0)).xyz;
            if (max(abs(spot.x), abs(spot.y)) < 0.98 && spot.z < 1.0) return sampleShadow(i, position, normal);
        }
        return 1.0;
    }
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

float sunVisibility(vec3 position, vec3 normal, float depth) {
    float shade = nearVisibility(position, normal, depth);
    return shade > 0.0 ? shade * farVisibility(position, normal) : 0.0;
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

float lampShade(uint lamp, vec3 position, vec3 normal) {
    vec4 shade = lamps.shades[lamp];
    if (shade.x + shade.y <= 0.0) return 1.0;
    vec4 place = lamps.places[lamp];
    vec3 v = position - place.xyz;
    v += normal * (length(v) * frame.passing.z * 5.0 + 0.002);
    vec3 a = abs(v);
    float deep = a.z;
    int face = v.z > 0.0 ? 4 : 5;
    vec2 spot = vec2(v.z > 0.0 ? v.x : -v.x, -v.y);
    if (a.x >= a.y && a.x >= a.z) {
        deep = a.x;
        face = v.x > 0.0 ? 0 : 1;
        spot = vec2(v.x > 0.0 ? -v.z : v.z, -v.y);
    } else if (a.y >= a.z) {
        deep = a.y;
        face = v.y > 0.0 ? 2 : 3;
        spot = vec2(v.x, v.y > 0.0 ? v.z : -v.z);
    }
    int codes = int((face < 3 ? shade.x : shade.y) + 0.5);
    int code = (codes >> ((face % 3) * 7)) & 127;
    if (code == 0) return 1.0;
    deep = max(deep, shade.z);
    float span = place.w - shade.z;
    float height = ((place.w + shade.z) - 2.0 * place.w * shade.z / deep) / span;
    vec3 at = vec3(spot / (deep * 1.03), height) * 0.5 + 0.5;
    if (at.z >= 1.0) return 1.0;
    float turn = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715)))) * 6.2831853;
    vec2 across = vec2(cos(turn), sin(turn));
    int taps = max(SHADOW_TAPS, 4);
    float sum = 0.0;
    for (int i = 0; i < taps; i++) {
        float angle = float(i) * 2.3999632;
        float reach = sqrt((float(i) + 0.5) / float(taps)) * shade.w * 0.5;
        vec2 offset = vec2(cos(angle), sin(angle)) * reach;
        offset = vec2(offset.x * across.x - offset.y * across.y, offset.x * across.y + offset.y * across.x);
        sum += lampShadowTexel(code - 1, vec3(at.xy + offset, at.z));
    }
    return sum / float(taps);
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
            if (LAMP_SHADOWS && beam * facing > 0.0) beam *= lampShade(lamp, position, normal);
            sum += lamps.colors[lamp].rgb * (beam * facing * window * window / (squared + 0.3));
        }
    }
    return sum;
}
