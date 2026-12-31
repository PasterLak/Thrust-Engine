#ifdef SOFT_SHADOWS
HELD const int SEARCHES = 8;
HELD const float WIDEST_SHADOW = 28.0;

float softShadow(int layer, vec3 spot, float facing) {
    vec3 deep = vec3(frame.cascades[layer][0][2], frame.cascades[layer][1][2], frame.cascades[layer][2][2]);
    float meters = 2.0 / max(length(deep), 1e-9);
    float slope = min(sqrt(max(1.0 - facing * facing, 0.0)) / max(facing, 0.1), 4.0);
    float turn = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715)))) * 6.2831853;
    float texels = 1.0 / frame.cascadeTexels[layer];
    float search = clamp(frame.looks.z * min(meters, 30.0) * texels, 2.0, WIDEST_SHADOW);
    float sum = 0.0;
    float found = 0.0;
    for (int i = 0; i < SEARCHES; i++) {
        float angle = turn + float(i) * 2.3999632;
        float reach = sqrt((float(i) + 0.5) / float(SEARCHES)) * search;
        float code = shadowDepthTexel(layer, spot.xy + vec2(cos(angle), sin(angle)) * (reach * frame.shadowTexel));
        float raised = (spot.z - code) * meters - reach / texels * slope * 0.5;
        if (raised > 0.02) {
            sum += raised;
            found += 1.0;
        }
    }
    if (found < 0.5) return 1.0;
    float wide = clamp(sum / found * frame.looks.z * texels, 1.2, WIDEST_SHADOW);
    int taps = max(SHADOW_TAPS, 16);
    float lit = 0.0;
    for (int i = 0; i < taps; i++) {
        float angle = turn + float(i) * 2.3999632;
        float reach = sqrt((float(i) + 0.5) / float(taps)) * wide;
        float lower = max(reach - 1.8, 0.0) / texels * slope * 0.5 / meters;
        lit += shadowTexel(layer, vec3(spot.xy + vec2(cos(angle), sin(angle)) * (reach * frame.shadowTexel), spot.z - lower));
    }
    return lit / float(taps);
}
#endif

#ifdef OCCLUSION
float contactShade(float depth) {
    if (frame.looks.x <= 0.0) return 1.0;
    vec2 spot = pixel * 0.5 - 0.5;
    ivec2 base = ivec2(floor(spot));
    vec2 part = spot - vec2(base);
    ivec2 last = occlusionSize() - 1;
    float sum = 0.0;
    float whole = 0.0;
    for (int i = 0; i < 4; i++) {
        ivec2 corner = ivec2(i & 1, i >> 1);
        vec4 other = occlusionTexel(clamp(base + corner, ivec2(0), last));
        float code = other.g + other.b / 255.0 + other.a / 65025.0;
        float away = abs(8.0 * code / max(1.0 - code, 1e-4) - depth);
        vec2 near = mix(1.0 - part, part, vec2(corner)) + 0.05;
        float share = near.x * near.y * saturate(1.0 - away / (depth * 0.05 + 0.03));
        sum += other.r * share;
        whole += share;
    }
    float found = whole > 0.001 ? sum / whole : 1.0;
    return saturate(1.0 - (1.0 - found) * frame.looks.x);
}
#endif

float sampleShadow(int layer, vec3 position, vec3 normal) {
    float slope = 1.0 - saturate(dot(normal, frame.light));
    vec3 moved = position + normal * (frame.cascadeTexels[layer] * (0.8 + 1.6 * slope));
    vec3 spot = (frame.cascades[layer] * vec4(moved, 1.0)).xyz * 0.5 + 0.5;
    if (spot.z >= 1.0) return 1.0;
#ifdef SOFT_SHADOWS
    if (frame.looks.z > 0.0) return softShadow(layer, spot, 1.0 - slope);
#endif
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

HELD vec3 bounced;

float coverAt(vec2 cell, float height) {
    if (cell.x < 0.0 || cell.y < 0.0 || cell.x >= frame.shelterSize.y || cell.y >= frame.shelterSize.z) return 0.0;
    vec4 code = shelterTexel(ivec2(cell)) * 255.0;
    float steps = code.x + code.y * 256.0;
    if (steps < 0.5) return 0.0;
    return ramp(-0.1, 0.0, frame.shelterPlace.w + steps * frame.shelterSize.x - height);
}

float openness(vec3 position, vec3 normal) {
    if (!SHELTER || frame.shelterSize.y < 1.0 || frame.shelterSize.w > 0.0) return 1.0;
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

HELD float opened;

ivec2 bakedSpot(ivec3 probe) {
    ivec3 size = ivec3(frame.shelterSize.xyz);
    int across = int(frame.shelterSize.w);
    return ivec2(probe.x + size.x * 3 * (probe.y % across), probe.z + size.z * (probe.y / across));
}

float freeWay(uint walls, vec3 way) {
    if (walls == 0u) return 0.0;
    uvec3 codes = uvec3(way.x < 0.0 ? walls >> 5 : walls, way.y < 0.0 ? walls >> 15 : walls >> 10, way.z < 0.0 ? walls >> 25 : walls >> 20) & 31u;
    vec3 free = vec3(codes) / 31.0;
    vec3 seen = max(saturate((free - abs(way)) * 10.0 + 0.5), step(vec3(0.999), free));
    return seen.x * seen.y * seen.z;
}

vec3 indirectLight(vec3 position, vec3 smoothNormal, vec3 normal, float covered) {
    opened = covered;
    if (frame.shelterSize.w <= 0.0) return mix(bounced, skyLight(normal), covered);
    vec3 last = frame.shelterSize.xyz - 1.0;
    vec3 spot = (position - frame.shelterPlace.xyz) * frame.shelterPlace.w + smoothNormal * 0.3;
    vec3 edge = min(spot, last - spot);
    float inside = saturate(min(edge.x, min(edge.y, edge.z)));
    if (inside <= 0.0) return skyLight(normal);
    vec3 base = min(floor(spot), last - 1.0);
    vec3 part = spot - base;
    int wide = int(frame.shelterSize.x);
    vec3 turned = vec3(0.0);
    vec3 mean = vec3(0.0);
    float open = 0.0;
    float whole = 0.0;
    for (int i = 0; i < 8; i++) {
        ivec3 corner = ivec3(i & 1, (i >> 1) & 1, i >> 2);
        vec3 way = part - vec3(corner);
        vec3 near = 1.0 - abs(way);
        ivec2 at = bakedSpot(ivec3(base) + corner);
        uvec4 bytes = uvec4(shelterTexel(at + ivec2(wide * 2, 0)) * 255.0 + 0.5);
        uint walls = bytes.x | (bytes.y << 8) | (bytes.z << 16) | (bytes.w << 24);
        float close = near.x * near.y * near.z;
        float share = close * 0.00002 + (close + 0.002) * freeWay(walls, way);
        vec4 code = shelterTexel(at);
        vec4 toward = shelterTexel(at + ivec2(wide, 0));
        vec3 glow = code.rgb * exp2(code.a * 255.0 - 128.0) * share;
        turned += (toward.xyz * 255.0 - 128.0) / 127.0 * dot(glow, vec3(0.2126, 0.7152, 0.0722));
        mean += glow;
        open += toward.w * share;
        whole += share;
    }
    whole = max(whole, 1e-9);
    opened = mix(1.0, open / whole, inside);
    bounced = mean / whole;
    turned /= max(dot(mean, vec3(0.2126, 0.7152, 0.0722)), 1e-9);
    float narrow = clamp(length(turned), 1e-4, 1.0);
    float even = (1.0 - narrow) / (1.0 + narrow);
    float along = saturate(0.5 + 0.5 * dot(turned, normal) / narrow);
    float shape = even + (1.0 - even) * (2.0 + 2.0 * narrow) * pow(along, 1.0 + 2.0 * narrow);
    return mix(skyLight(normal), bounced * shape, inside);
}
