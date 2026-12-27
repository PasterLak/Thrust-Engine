#ifndef THRUST_TERRAIN
#define THRUST_TERRAIN
#include "surface.slang"

static const float LAYER_SIZES[6] = { 3.5, 5.0, 1.8, 2.1, 1.5, 2.0 };
static const uint LAYER_ROCK = 1;
static const uint LAYER_LEAVES = 2;
static const uint LAYER_PEBBLES = 3;
static const uint LAYER_TWIGS = 4;
static const uint LAYER_GRAVEL = 5;
static const uint LAYER_PICTURE = 6;
static const uint LAYER_HORIZON = 7;

struct RockSample {
    float3 color;
    float3 tilt;
}

float meanLight(uint entry, float lod) {
    return entry == NO_TEXTURE ? 1.0 : max(luminance(sampleMap(entry, float2(0.5), lod).rgb), 1e-3);
}

float4 scatteredTexture(uint slot, float2 p, float meters, float lod, int axis) {
    float pick = valueNoise(p / meters * 0.37 + 5.0) * 7.0;
    float base = floor(pick);
    float share = smoothstep(0.25, 0.75, pick - base);
    float2 a = float2(hash21(float2(base, 3.1)), hash21(float2(base, 8.7)));
    float2 b = float2(hash21(float2(base + 1.0, 3.1)), hash21(float2(base + 1.0, 8.7)));
    if (share <= 0.0) return samplePlanar(slot, p / meters + a, meters, lod, axis);
    if (share >= 1.0) return samplePlanar(slot, p / meters + b, meters, lod, axis);
    return lerp(samplePlanar(slot, p / meters + a, meters, lod, axis), samplePlanar(slot, p / meters + b, meters, lod, axis), share);
}

RockSample rockFace(Material material, float3 p, float3 n, float meters, float cone) {
    RockSample rock = {};
    float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters), 0.0, 9.0);
    float3 weights = pow(abs(n), 5.0);
    weights /= weights.x + weights.y + weights.z;
    float2 planes[3] = { p.zy, p.xz, p.xy };
    for (int axis = 0; axis < 3; axis++) {
        if (weights[axis] < 0.06) continue;
        rock.color += scatteredTexture(material.albedo, planes[axis], meters, lod, axis).rgb * weights[axis];
        float2 xy = material.normal == NO_TEXTURE ? float2(0.0) : scatteredTexture(material.normal, planes[axis], meters, lod, axis).rg * 2.0 - 1.0;
        float3 tilt = axis == 0 ? float3(0.0, xy.y, xy.x) : axis == 1 ? float3(xy.x, 0.0, xy.y) : float3(xy.x, xy.y, 0.0);
        rock.tilt += tilt * weights[axis];
    }
    return rock;
}

float crevices(float2 p, float warp) {
    float wide = 1.0 - abs(valueNoise(float2(p.x * 0.085 + warp * 2.5, p.y * 0.017 + warp)) * 2.0 - 1.0);
    float thin = 1.0 - abs(valueNoise(float2(p.x * 0.31 - warp * 3.0, p.y * 0.055)) * 2.0 - 1.0);
    return max(smoothstep(0.84, 0.99, wide), smoothstep(0.88, 1.0, thin) * 0.7);
}

float3 cliffColor(Material material, float3 p, float3 n, float cone, out float3 tilt) {
    RockSample near = rockFace(material, p, n, 6.0, cone);
    RockSample middle = rockFace(material, p + 31.0, n, 27.0, cone);
    RockSample far = rockFace(material, p + 77.0, n, 118.0, cone);
    float close = saturate(1.6 - cone * 9.0);
    tilt = near.tilt * close * 0.8 + middle.tilt * 0.75 + far.tilt * 0.4;
    float mean = meanLight(material.albedo, 10.0);
    float value = mean * pow(max(luminance(middle.color) / mean, 0.05), 1.35);
    value *= lerp(1.0, luminance(far.color) / mean, 0.7) * lerp(1.0, luminance(near.color) / mean, 0.35 + 0.65 * close);
    float warp = fbm(p.xz * 0.013 + p.y * 0.009, 4);
    float bed = dot(p, float3(0.19, 0.93, 0.31)) * 0.045 + warp * 5.0;
    float strata = lerp(valueNoise(float2(bed, 3.0)), valueNoise(float2(bed * 4.3, 9.0)), 0.4);
    float3 pale = lerp(float3(0.86, 0.88, 0.92), float3(1.02, 0.93, 0.82), smoothstep(0.3, 0.7, valueNoise(p.xz * 0.011 + p.y * 0.017)));
    float bench = valueNoise(float2(bed * 11.0, warp * 6.0));
    tilt.y += (bench - 0.5) * 0.7;
    float3 stone = value * pale * lerp(0.62, 1.25, strata) * lerp(0.8, 1.12, bench);
    float2 facing = n.xz * n.xz + 1e-4;
    float sided = smoothstep(0.35, 0.65, facing.x / (facing.x + facing.y));
    float run = lerp(fbm(float2(p.x * 0.13 + warp * 2.0, p.y * 0.012), 4), fbm(float2(p.z * 0.13 + warp * 2.0 + 40.0, p.y * 0.012), 4), sided);
    float streak = smoothstep(0.55, 0.8, run);
    float cracked = lerp(crevices(p.xy, warp), crevices(p.zy + 40.0, warp), sided);
    stone *= lerp(1.0, 0.38, cracked * smoothstep(0.9, 0.7, n.y));
    stone *= lerp(1.0, 0.5, streak * smoothstep(0.8, 0.5, n.y));
    float lichen = smoothstep(0.55, 0.75, fbm(p.xz * 0.21 + p.y * 0.17, 4));
    return lerp(stone, stone * float3(0.95, 1.0, 0.62) + float3(0.006, 0.008, 0.0), lichen * 0.6);
}

float3 heathColor(float3 p, float3 tint, float cone, out float2 bump) {
    float2 q = p.xz;
    float2 lean = float2(p.y, -p.y) * 0.5;
    float kept = saturate(1.6 - cone * 0.9);
    float clumps = fbm((q + lean) * 0.42 + 13.0, 3);
    float shrubs = smoothstep(0.5, 0.62, clumps + (fbm(q * 0.045 + 60.0, 3) - 0.5) * 0.9);
    float leaf = lerp(0.5, valueNoise((q + lean) * 2.7), kept);
    float step = 0.35;
    bump = float2(valueNoise((q + lean) * 0.9 + float2(step, 0.0)), valueNoise((q + lean) * 0.9 + float2(0.0, step))) - valueNoise((q + lean) * 0.9);
    bump *= kept * lerp(0.35, 1.5, shrubs);
    float3 grass = tint * lerp(0.62, 1.12, leaf);
    float3 bush = lerp(float3(0.014, 0.026, 0.008), float3(0.05, 0.072, 0.018), leaf);
    float3 autumn = float3(0.11, 0.055, 0.02);
    bush = lerp(bush, autumn, smoothstep(0.64, 0.78, valueNoise(q * 0.09 + 11.0)) * 0.5);
    return lerp(grass, bush, shrubs * 0.88);
}

void washShore(Frame* frame, inout Surface surface, float cone, bool detailed) {
    float height = surface.place.y;
    float2 p = surface.place.xz;
    float ragged = (valueNoise(p * 0.9) - 0.5) * 0.22;
    float damp = smoothstep(0.62, 0.08, height + ragged);
    surface.albedo *= lerp(1.0, 0.5, damp);
    surface.roughness = lerp(surface.roughness, 0.42, damp);
    if (!detailed || height > 0.3) return;
    float above = swashLevel(frame, p) - height;
    float left = swashFilm(frame, p, height, 0.05) * smoothstep(-0.3, -0.1, height);
    surface.roughness = lerp(surface.roughness, 0.14, left);
    surface.albedo *= lerp(1.0, 0.8, left);
    float film = smoothstep(-0.004, 0.03, above) * smoothstep(-0.3, -0.1, height);
    float2 ripple = float2(valueNoise(p * 7.0 + frame->time * 1.1), valueNoise(p * 7.0 + 30.0 - frame->time)) - 0.5;
    surface.shading = normalize(lerp(surface.shading, normalize(float3(ripple.x * 0.12, 1.0, ripple.y * 0.12)), film * 0.8));
    surface.roughness = lerp(surface.roughness, 0.1, film);
    surface.albedo *= lerp(1.0, 0.85, film);
    float rim = smoothstep(-0.006, 0.006, above) * smoothstep(0.05, 0.012, above);
    if (rim > 0.0 && cone < 0.06) {
        float lace = bubbles(p * 9.0 + ripple) * 0.6 + bubbles(p * 23.0) * 0.5;
        surface.albedo = lerp(surface.albedo, float3(0.62, 0.65, 0.66), smoothstep(0.3, 1.05, lace) * lerp(0.25, 1.0, valueNoise(p * 71.0)) * rim * 0.5 * smoothstep(0.06, 0.02, cone));
    }
}

float pictured(Frame* frame, uint index, float2 q) {
    float half = frame->materials[index].verge;
    return smoothstep(half * 0.94, half * 0.99, max(abs(q.x), abs(q.y)));
}

float3 pictureLayer(Material picture, uint slot, float2 q, float cone) {
    float meters = 1.0 / picture.uvScale;
    float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters), -2.0, 8.0);
    return samplePlanar(slot, q / meters + 0.5, meters, lod, 1).rgb;
}

float3 aerialColor(Frame* frame, uint index, float2 q, float cone) {
    float away = pictured(frame, index, q);
    float3 color = float3(0.0);
    if (away < 1.0) {
        Material near = frame->materials[index + LAYER_PICTURE];
        color += pictureLayer(near, near.albedo, q, cone) * (1.0 - away);
    }
    if (away > 0.0) {
        Material far = frame->materials[index + LAYER_HORIZON];
        color += pictureLayer(far, far.albedo, q, cone) * away;
    }
    float3 dry = float3(1.45, 1.0, 0.55);
    return color * lerp(float3(1.0), dry, frame->autumn * 0.45 * smoothstep(-0.004, 0.02, color.g - color.r));
}

void shadePictured(Frame* frame, uint index, inout Surface surface, float cone, bool detailed, float3 direction) {
    float2 q = surface.place.xz;
    float3 n = surface.shading;
    float range = length(surface.position - frame->eye);
    float3 cover = float3(0.0);
    float away = pictured(frame, index, q);
    if (away < 1.0) {
        Material near = frame->materials[index + LAYER_PICTURE];
        cover = pictureLayer(near, near.arm, q, cone) * (1.0 - away);
    }
    if (away > 0.0) {
        Material far = frame->materials[index + LAYER_HORIZON];
        cover += pictureLayer(far, far.arm, q, cone) * away;
    }
    float mixed = valueNoise(q * 0.9) * 0.5 + valueNoise(q * 3.1) * 0.5;
    float woods = smoothstep(0.35, 0.65, cover.r + (mixed - 0.5) * 0.5);
    float bare = smoothstep(0.35, 0.65, cover.g + (mixed - 0.5) * 0.5);
    float twigs = smoothstep(0.42, 0.58, valueNoise(q * 0.33 + 31.0) + (mixed - 0.5) * 0.4);
    uint layer = woods > 0.5 ? (twigs > 0.5 ? LAYER_TWIGS : LAYER_LEAVES) : bare > 0.5 ? LAYER_GRAVEL : 0;
    if (detailed && (frame->features & USE_RELIEF) != 0 && range < 14.0 && layer != LAYER_GRAVEL) {
        float meters = LAYER_SIZES[layer];
        float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters), 0.0, 9.0);
        float2 shift = reliefOffset(frame, frame->materials[index + layer], q / meters, direction, float3(meters, 0.0, 0.0), float3(0.0, 0.0, meters), surface.smooth, lod);
        q += shift * meters * smoothstep(14.0, 8.0, range);
    }
    float close = smoothstep(140.0, 12.0, range);
    float3 aerial = aerialColor(frame, index, q, cone);
    float3 color = aerial;
    if (close > 0.0) {
        uint turf = frame->materials[index].albedo;
        float mean = meanLight(turf, 9.0);
        float blades = luminance(worldTexture(turf, q, 1.7, cone)) / mean;
        float broad = luminance(worldTexture(turf, q.yx + 3.7, 6.1, cone)) / mean;
        color *= lerp(1.0, clamp(blades, 0.25, 2.2) * lerp(1.0, broad, 0.35), close * 0.85);
        if (bare > 0.0) {
            uint gravel = frame->materials[index + LAYER_GRAVEL].albedo;
            float level = meanLight(gravel, 9.0);
            color = lerp(color, aerial * lerp(1.0, luminance(worldTexture(gravel, q, 2.0, cone)) / level, 0.45), bare * close);
        }
        if (woods > 0.0) {
            float3 litter = lerp(worldTexture(frame->materials[index + LAYER_LEAVES].albedo, q, 1.8, cone), worldTexture(frame->materials[index + LAYER_TWIGS].albedo, q, 1.5, cone), twigs);
            litter = lerp(litter, float3(luminance(litter)), 0.4) * float3(0.46, 0.48, 0.4);
            float moss = smoothstep(0.4, 0.62, valueNoise(q * 0.21 + 9.0) * 0.6 + mixed * 0.5) * (1.0 - frame->autumn * 0.7);
            litter = lerp(litter, luminance(litter) * float3(0.62, 1.15, 0.3), moss * 0.75);
            color = lerp(color, litter, woods * close);
        }
    }
    surface.albedo = color;
    surface.roughness = 0.95;
    surface.metal = 0.0;
    surface.soil = 1.0;
    if (!detailed || cone >= 0.15) return;
    float2 xy = worldTilt(frame->materials[index + layer].normal, q, LAYER_SIZES[layer], cone);
    float3 t, b;
    basis(n, t, b);
    float3 bent = normalize(n + (t * xy.x + b * xy.y) * smoothstep(0.15, 0.03, cone) * (layer == LAYER_GRAVEL ? 0.3 : 1.0));
    if (dot(bent, surface.normal) > 0.05) surface.shading = bent;
}

void shadeTerrain(Frame* frame, uint index, inout Surface surface, float cone, bool detailed, float3 direction) {
    if (frame->materials[index].verge > 0.0) {
        shadePictured(frame, index, surface, cone, detailed, direction);
        return;
    }
    float3 p = surface.place;
    float3 n = surface.shading;
    float2 q = p.xz;
    float range = length(surface.position - frame->eye);
    float fine = valueNoise(q * 0.7) * 0.5 + valueNoise(q * 2.9) * 0.3;
    float detail = fbm(q * 0.11 + p.y * 0.05, 4) - 0.5;
    float outcrop = smoothstep(0.52, 0.74, fbm(float2(q.x + q.y * 0.4, p.y * 1.6 + q.y * 0.3) * 0.045, 5)) * smoothstep(0.985, 0.9, n.y);
    float exposure = n.y + detail * 0.4 - outcrop * 0.16 - smoothstep(90.0, 300.0, p.y) * 0.12;
    float steep = smoothstep(0.8, 0.7, exposure);
    float scree = smoothstep(0.9, 0.82, exposure) * (1.0 - steep) * smoothstep(12.0, 45.0, p.y);
    float beach = smoothstep(1.5, 0.5, p.y + (fine - 0.4) * 1.4);
    float twigs = smoothstep(0.5, 0.6, fbm(q * 0.13 + 31.0, 3) + (fine - 0.4) * 0.25);
    float leaves = smoothstep(0.55, 0.64, fbm(q * 0.17 + 77.0, 3) + frame->autumn * 0.05 + (fine - 0.4) * 0.25);
    float bare = barePatch(q);
    uint layer = steep > 0.5 ? LAYER_ROCK : beach > 0.5 ? LAYER_PEBBLES : bare > 0.5 ? LAYER_GRAVEL : leaves > 0.5 ? LAYER_LEAVES : twigs > 0.5 ? LAYER_TWIGS : 0;
    if (detailed && (frame->features & USE_RELIEF) != 0 && range < 14.0 && layer != LAYER_ROCK) {
        float meters = LAYER_SIZES[layer];
        float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters), 0.0, 9.0);
        float2 shift = reliefOffset(frame, frame->materials[index + layer], q / meters, direction, float3(meters, 0.0, 0.0), float3(0.0, 0.0, meters), surface.smooth, lod);
        q += shift * meters * smoothstep(14.0, 8.0, range);
    }
    float3 tint = meadowTint(frame, q);
    float close = smoothstep(110.0, 25.0, range);
    float ground = saturate(luminance(worldTexture(frame->materials[index].albedo, q, 3.5, cone)) * 5.0);
    float2 bump = float2(0.0);
    float3 color = tint * lerp(0.45, 1.25, ground);
    if (close < 1.0) color = lerp(heathColor(p, tint, cone, bump) * lerp(0.7, 1.15, ground), color, close);
    if (close > 0.0) {
        float3 turf = worldTexture(frame->materials[index].albedo, q, 1.7, cone);
        turf = lerp(turf, float3(luminance(turf)), 0.6);
        color = lerp(color, worldTexture(frame->materials[index + LAYER_TWIGS].albedo, q, 1.5, cone) * 0.75, twigs * close * 0.85);
        color = lerp(color, worldTexture(frame->materials[index + LAYER_LEAVES].albedo, q, 1.8, cone) * 0.7, leaves * close * 0.85);
        color *= lerp(1.0, 0.42, close);
        color = lerp(color, tint * turf * 3.4 + turf * 0.06, close * 0.7 * smoothstep(0.7, 1.4, p.y));
        if (bare > 0.0) {
            float height = worldTexture(frame->materials[index + LAYER_GRAVEL].height, q, 2.0, cone).r;
            color = lerp(color, worldTexture(frame->materials[index + LAYER_GRAVEL].albedo, q, 2.0, cone) * float3(0.36, 0.37, 0.33), heightBlend(bare, height) * close);
        }
    }
    if (scree > 0.0) {
        float3 rubble = worldTexture(frame->materials[index + LAYER_GRAVEL].albedo, q, 5.3, cone);
        color = lerp(color, luminance(rubble) * float3(0.62, 0.63, 0.65), scree * 0.75);
    }
    float forest = smoothstep(0.45, 0.62, fbm(q * 0.013 + 21.0, 4)) * smoothstep(210.0, 130.0, p.y) * smoothstep(9.0, 30.0, p.y);
    float crowns = valueNoise(q * 0.31) * valueNoise(q * 0.13 + 5.0);
    color = lerp(color, lerp(float3(0.012, 0.022, 0.009), float3(0.032, 0.05, 0.014), crowns * 1.6), forest * 0.8 * smoothstep(250.0, 700.0, range));
    if (beach > 0.0) {
        float3 shore = worldTexture(frame->materials[index + LAYER_PEBBLES].albedo, q, 2.1, cone);
        float pebbles = range < 40.0 ? heightBlend(beach, worldTexture(frame->materials[index + LAYER_PEBBLES].height, q, 2.1, cone).r) : beach;
        color = lerp(color, lerp(shore, float3(luminance(shore)), 0.35) * 0.75, pebbles);
    }
    float3 rough = normalize(n - float3(bump.x, 0.0, bump.y) * (1.0 - close));
    if (steep > 0.0) {
        float3 tilt;
        float3 stone = cliffColor(frame->materials[index + LAYER_ROCK], p, n, cone, tilt);
        float ledge = smoothstep(0.5, 0.72, fine * 0.7 + (n.y + tilt.y * 0.4 - 0.45)) * smoothstep(260.0, 90.0, p.y);
        stone = lerp(stone, tint * 0.75, ledge * 0.7);
        color = lerp(color, stone, steep);
        rough = normalize(lerp(rough, normalize(n + tilt * 0.75), steep));
    }
    if (p.y > 110.0) {
        float broad = fbm(q * 0.021 + 3.0, 4);
        float gullies = fbm(float2(q.x * 0.05 + detail, q.y * 0.05 - p.y * 0.01), 4);
        float crumbs = valueNoise(q * 0.17 + p.y * 0.05) * 0.6 + valueNoise(q * 0.51 + p.y * 0.13) * 0.4 - 0.5;
        float snow = smoothstep(205.0, 275.0, p.y + (broad - 0.5) * 200.0 + (gullies - 0.5) * 150.0 + crumbs * 60.0);
        snow *= smoothstep(0.57, 0.67, n.y + detail * 0.5 + (gullies - 0.5) * 0.35 + crumbs * 0.28);
        color = lerp(color, float3(0.78, 0.82, 0.88), snow);
        rough = normalize(lerp(rough, n, snow * 0.7));
    }
    surface.albedo = color;
    surface.roughness = 0.95;
    surface.metal = 0.0;
    surface.soil = 1.0;
    if (detailed) {
        float3 bent = rough;
        if (cone < 0.15 && layer != LAYER_ROCK) {
            float2 xy = worldTilt(frame->materials[index + layer].normal, q, LAYER_SIZES[layer], cone);
            float3 t, b;
            basis(n, t, b);
            bent = normalize(bent + (t * xy.x + b * xy.y) * smoothstep(0.15, 0.03, cone));
        }
        if (dot(bent, surface.normal) > 0.05) surface.shading = bent;
    }
    if (p.y < 0.9) washShore(frame, surface, cone, detailed);
}

float scannedCracks(Material scan, float2 p, float cone) {
    static const float CELL = 4.6;
    float2 cell = floor(p / CELL);
    float seed = hash21(cell + 13.0);
    if (seed > 0.42) return 0.0;
    float reach = lerp(1.0, 1.9, frac(seed * 91.0));
    float2 middle = (cell + 0.5) * CELL + (float2(hash21(cell + 3.0), hash21(cell + 29.0)) - 0.5) * (CELL - reach * 2.0 - 0.3);
    float2 away = p - middle;
    float ragged = (fbm(p * 1.4 + 11.0, 3) - 0.5) * 1.3;
    float inside = smoothstep(reach, reach * 0.45, length(away) + ragged);
    if (inside <= 0.0) return 0.0;
    float turn = seed * 97.0;
    float2 place = float2(away.x * cos(turn) - away.y * sin(turn), away.x * sin(turn) + away.y * cos(turn)) + frac(seed * 531.0) * 2.4;
    float3 photo = worldTexture(scan.albedo, place, 2.4, max(cone, 0.0035));
    return smoothstep(0.075, 0.03, luminance(photo)) * inside;
}

float potholeDepth(float2 p) {
    static const float CELL = 7.0;
    float2 cell = floor(p / CELL);
    float seed = hash21(cell + 71.0);
    if (seed > 0.09) return 0.0;
    float reach = lerp(0.16, 0.42, frac(seed * 173.0));
    float2 middle = (cell + 0.5) * CELL + (float2(hash21(cell + 5.0), hash21(cell + 43.0)) - 0.5) * (CELL - 2.0);
    float ragged = (fbm(p * 5.0 + 17.0, 3) - 0.5) * 0.7;
    return smoothstep(reach, reach * 0.55, length(p - middle) + ragged * reach);
}

void wearTarmac(Frame* frame, uint index, inout Surface surface, float cone, bool detailed) {
    Material material = frame->materials[index];
    float2 q = surface.place.xz;
    float meters = 1.0 / material.uvScale;
    float2 turned = float2(q.x * 0.81 - q.y * 0.59, q.x * 0.59 + q.y * 0.81) * 0.83 + 7.3;
    float mixed = smoothstep(0.35, 0.65, valueNoise(q * 0.9 + 21.0) * 0.6 + valueNoise(q * 2.7) * 0.4);
    float3 other = worldTexture(material.albedo, turned, meters, cone) * material.color;
    surface.albedo = lerp(surface.albedo, other, mixed);
    float broad = fbm(q * 0.16 + 31.0, 3);
    surface.albedo *= lerp(0.72, 1.3, broad);
    if (cone > 0.05 || !detailed) return;
    float cracks = scannedCracks(frame->materials[index + 1], q, cone);
    surface.albedo *= lerp(1.0, 0.3, cracks);
    surface.occlusion *= lerp(1.0, 0.6, cracks);
    surface.roughness = lerp(surface.roughness, 0.95, cracks);
    float hole = potholeDepth(q);
    if (hole <= 0.0) return;
    static const float STEP = 0.015;
    float2 slope = (float2(potholeDepth(q + float2(STEP, 0.0)), potholeDepth(q + float2(0.0, STEP))) - hole) * 0.03 / STEP;
    surface.shading = normalize(surface.shading + float3(slope.x, 0.0, slope.y));
    float gravel = valueNoise(q * 55.0) * 0.6 + valueNoise(q * 23.0) * 0.4;
    surface.albedo = lerp(surface.albedo, float3(0.105, 0.095, 0.08) * lerp(0.45, 1.6, gravel), hole * 0.85);
    surface.occlusion *= lerp(1.0, 0.65, hole);
    surface.roughness = lerp(surface.roughness, 0.95, hole);
}

float blendVerge(Frame* frame, Material material, inout Surface surface, float edge, float cone, bool detailed, float3 direction) {
    float2 q = surface.place.xz;
    if (frame->materials[material.base].verge > 0.0) {
        float dirt = smoothstep(-0.5, 0.05, edge + (fbm(q * 1.9, 3) - 0.5) * 0.8);
        surface.albedo *= lerp(1.0, 0.78, dirt);
        return smoothstep(-0.03, 0.05, edge - material.verge + (valueNoise(q * 9.0) - 0.5) * 0.06);
    }
    float broad = fbm(q * 0.38 + 9.0, 3) - 0.5;
    float ragged = fbm(q * 1.9, 3) - 0.5;
    float outer = edge - material.verge + broad * 1.1 + ragged * 0.4;
    float limit = edge - material.verge;
    float covered = smoothstep(-0.35, 0.45, outer);
    covered = max(covered * smoothstep(-0.9, -0.3, limit), smoothstep(0.3, 0.62, limit));
    float gravel = material.verge > 0.0 ? smoothstep(-0.55, 0.3, edge + broad * 0.7 + ragged * 0.5) : 0.0;
    float dust = material.verge > 0.0 ? smoothstep(-1.5, 0.0, edge + broad * 1.6) : 0.0;
    surface.albedo = lerp(surface.albedo, surface.albedo * float3(0.82, 0.74, 0.62) + float3(0.012, 0.009, 0.005), dust * 0.7);
    float stones = 0.5;
    if (gravel > 0.0) {
        Material layer = frame->materials[material.base + LAYER_GRAVEL];
        float meters = LAYER_SIZES[LAYER_GRAVEL];
        float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters), 0.0, 9.0);
        float2 place = q;
        if (detailed && (frame->features & USE_RELIEF) != 0 && cone < 0.03) {
            place += reliefOffset(frame, layer, q / meters, direction, float3(meters, 0.0, 0.0), float3(0.0, 0.0, meters), surface.smooth, lod) * meters;
        }
        stones = worldTexture(layer.height, place, meters, cone).r;
        float over = saturate((gravel * 1.75 - 1.0 + stones) * 4.0);
        float3 rubble = worldTexture(layer.albedo, place, meters, cone);
        rubble = lerp(rubble, float3(luminance(rubble)), 0.35) * float3(0.44, 0.45, 0.45);
        surface.albedo = lerp(surface.albedo, rubble, over);
        surface.roughness = lerp(surface.roughness, 0.92, over);
        surface.metal *= 1.0 - over;
        surface.occlusion = lerp(surface.occlusion, lerp(0.55, 1.0, stones), over);
        if (detailed) {
            float2 xy = worldTilt(layer.normal, place, meters, cone);
            float3 bent = normalize(surface.smooth + float3(xy.x, 0.0, xy.y));
            surface.shading = normalize(lerp(surface.shading, bent, over));
        }
        surface.soil = over * 0.6;
    }
    return covered <= 0.0 ? 0.0 : saturate((covered * 1.8 - 0.9 + (0.5 - stones) * 0.8) * 2.0);
}

void coverWithGround(inout Surface surface, Surface ground, float hidden) {
    surface.albedo = lerp(surface.albedo, ground.albedo, hidden);
    surface.roughness = lerp(surface.roughness, ground.roughness, hidden);
    surface.metal *= 1.0 - hidden;
    surface.occlusion = lerp(surface.occlusion, 1.0, hidden);
    surface.shading = normalize(lerp(surface.shading, ground.shading, hidden));
    surface.soil = lerp(surface.soil, 1.0, hidden);
}

#endif
