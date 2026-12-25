#ifndef THRUST_SNOW
#define THRUST_SNOW
#include "common.slang"

static const float3 SNOW_COLOR = float3(0.86, 0.89, 0.93);

float snowRelief(float2 p, float cone) {
    float drifts = valueNoise(p * 0.55 + 7.0) * 0.3 + valueNoise(p * 1.7) * 0.11;
    float near = saturate(1.5 - cone * 40.0);
    float2 combed = float2(p.x * 0.8 + p.y * 0.6, p.y * 0.8 - p.x * 0.6);
    float ripple = valueNoise(float2(combed.x * 5.3, combed.y * 1.3) + valueNoise(p * 0.9 + 5.0) * 0.8);
    drifts += ripple * ripple * 0.022 * smoothstep(0.42, 0.7, valueNoise(p * 0.31 + 41.0)) * saturate(1.5 - cone * 12.0);
    if (near <= 0.0) return drifts;
    float pillows = valueNoise(p * 4.6 + 3.0);
    float clods = valueNoise(p * 13.0 + 11.0);
    float crumbs = valueNoise(p * 48.0);
    return drifts + near * (pillows * pillows * 0.034 + clods * clods * 0.0075 + crumbs * 0.0008);
}

float wheelRuts(float2 p, float beyond) {
    float wander = (valueNoise(p * 0.19 + 11.0) - 0.5) * 0.34 + (valueNoise(p * 0.9 + 3.0) - 0.5) * 0.07;
    float middle = abs(beyond + 1.2 + wander);
    float ragged = (fbm(p * 7.0, 3) - 0.5) * 0.09;
    return smoothstep(0.27, 0.13, middle + ragged);
}

float snowReach(Frame* frame, Surface surface, float3 p) {
    if ((surface.flags & (FLAG_TERRAIN | FLAG_BLENDED | FLAG_GRASS)) == 0) return openToSky(frame, p);
    float open = 0.0;
    for (int i = 0; i < 8; i++) {
        float turn = float(i) * 2.39996;
        float reach = i < 4 ? 0.5 : 1.0;
        float2 uv = (p.xz - frame->home.xz + float2(cos(turn), sin(turn)) * reach) / SHELTER_EXTENT + 0.5;
        if (any(uv <= 0.0) || any(uv >= 1.0)) return 1.0;
        float roof = textures[frame->shelter].SampleLevel(samplers[1], uv, 0.0).r - (p.y - frame->home.y);
        open += 1.0 - smoothstep(0.45 + reach, 0.8 + reach * 1.2, roof);
    }
    return saturate(open * 0.25);
}

float3 snowGrain(Frame* frame, float2 q, float cone, inout float3 albedo) {
    if (frame->snowMaterial == NO_TEXTURE) return float3(0.0);
    Material material = frame->materials[frame->snowMaterial];
    float2 uv = q * material.uvScale;
    float2 turned = float2(uv.x * 0.8 - uv.y * 0.6, uv.x * 0.6 + uv.y * 0.8) * 0.41 + 0.37;
    float lod = max(10.0 + log2(material.uvScale * max(cone, 1e-6)), 0.0);
    float2 fine = sampleMap(material.normal, uv, lod).rg * 2.0 - 1.0;
    float2 wide = sampleMap(material.normal, turned, max(lod - 1.29, 0.0)).rg * 2.0 - 1.0;
    float shade = luminance(sampleMap(material.albedo, uv, lod).rgb) * luminance(sampleMap(material.albedo, turned, max(lod - 1.29, 0.0)).rgb);
    float usual = luminance(sampleMap(material.albedo, float2(0.5), 9.0).rgb);
    albedo *= clamp(lerp(1.0, shade / max(usual * usual, 1e-3), 0.45), 0.75, 1.08);
    float2 bent = float2(fine.x, -fine.y) + float2(wide.x * 0.8 - wide.y * 0.6, -wide.y * 0.8 - wide.x * 0.6) * 0.9;
    return float3(bent.x, 0.0, bent.y);
}

float treadHeight(float2 track) {
    float bars = sin((track.y + track.x * 1.1) * 105.0);
    float groove = smoothstep(0.012, 0.004, abs(track.x));
    return smoothstep(-0.25, 0.35, bars) * (1.0 - groove);
}

float pressedSnow(float2 p, float2 track) {
    return smoothstep(0.155, 0.115, track.x + (fbm(p * 11.0, 2) - 0.5) * 0.03);
}

void pressTread(inout Surface surface, float2 track, float3 across, float3 along, float cone) {
    float amount = surface.ruts * smoothstep(0.115, 0.09, track.x) * saturate(1.5 - cone * 70.0) * smoothstep(0.3, 0.6, fbm(surface.place.xz * 0.7 + 3.0, 2));
    if (amount <= 0.0) return;
    const float STEP = 0.004;
    float here = treadHeight(track);
    float2 rise = float2(treadHeight(track + float2(STEP, 0.0)), treadHeight(track + float2(0.0, STEP))) - here;
    rise = clamp(rise * (0.004 / STEP), -0.4, 0.4) * amount;
    surface.shading = normalize(surface.shading - across * rise.x - along * rise.y);
    surface.occlusion *= lerp(1.0, 0.62, (1.0 - here) * amount);
    surface.albedo *= lerp(1.0, 0.8, (1.0 - here) * amount);
}

float snowCover(Frame* frame, Surface surface, float cone, float lumps) {
    float3 p = surface.place;
    bool grass = has(surface.flags, FLAG_GRASS);
    bool leafy = has(surface.flags, FLAG_LEAFY);
    float shore = smoothstep(0.18, 0.6, p.y + (lumps - 0.5) * 0.35);
    float open = snowReach(frame, surface, surface.position + float3(0.0, leafy ? 0.3 : 0.12, 0.0));
    float reached = smoothstep(0.1, 0.75, open + (lumps - 0.5) * 0.7) * shore;
    if (grass) return reached * frame->snow * smoothstep(1.0, 0.15, surface.occlusion) * 0.9;
    float level = lerp(surface.smooth.y, surface.shading.y, leafy ? 0.0 : 0.35);
    if (leafy) level = 0.62 + 0.3 * abs(surface.shading.y);
    float need = lerp(1.12, leafy ? 0.66 : 0.52, frame->snow);
    float cover = smoothstep(need - 0.12, need + 0.1, level + (lumps - 0.5) * 0.45) * reached;
    if (surface.ruts <= 0.0) return cover;
    float worn = fbm(p.xz * 0.45 + 31.0, 3) * 0.62 + fbm(p.xz * 5.3 + 5.0, 3) * 0.26 + saturate(1.5 - cone * 40.0) * (fbm(p.xz * 37.0, 2) - 0.5) * 0.16 + 0.06;
    return cover * (1.0 - 0.8 * smoothstep(0.35, 0.95, surface.ruts) * smoothstep(0.46, 0.66, worn));
}

void applySnow(Frame* frame, inout Surface surface, float cone, bool detailed) {
    if (STUDIO || frame->snow <= 0.0 || surface.place.y < 0.0) return;
    if (has(surface.flags, FLAG_LAMP | FLAG_DRIP | FLAG_WAX | FLAG_CLOTH)) return;
    float3 p = surface.place;
    float2 q = p.xz + p.y * 0.31;
    float near = saturate(1.7 - cone * 2.5);
    float lumps = lerp(fbm(q * 0.11, 4), fbm(q * 1.9, 3), near);
    float cover = snowCover(frame, surface, cone, lumps);
    if (cover <= 0.0) return;
    bool leafy = has(surface.flags, FLAG_LEAFY);
    float3 packed = lerp(SNOW_COLOR, float3(0.5, 0.52, 0.56), surface.ruts * 0.75);
    float3 grain = detailed && !leafy && cone < 0.6 ? snowGrain(frame, q, cone, packed) : float3(0.0);
    surface.albedo = lerp(surface.albedo, packed, cover);
    surface.roughness = lerp(surface.roughness, 0.92, cover);
    surface.metal *= 1.0 - cover;
    surface.soil = lerp(surface.soil, 1.0, cover);
    surface.occlusion = lerp(surface.occlusion, 1.0, cover);
    surface.snow = cover;
    if (cover > 0.5) surface.water = false;
    if (leafy) return;
    float3 soft = surface.smooth;
    if (detailed && cone < 0.6) {
        float step = max(0.004, cone * 0.8);
        float here = snowRelief(q, cone);
        float2 rise = float2(snowRelief(q + float2(step, 0.0), cone), snowRelief(q + float2(0.0, step), cone)) - here;
        rise = clamp(rise / step, -0.8, 0.8);
        soft = normalize(soft - float3(rise.x, 0.0, rise.y) * saturate(1.4 - cone * 2.0) + grain * 0.42);
        float edge = cover * (1.0 - cover) * 4.0;
        surface.occlusion = lerp(surface.occlusion, 0.8, edge * 0.5);
    }
    if (dot(soft, surface.normal) < 0.05) soft = surface.smooth;
    surface.shading = normalize(lerp(surface.shading, soft, smoothstep(0.2, 0.8, cover)));
}

float3 snowGlitter(Frame* frame, float3 position, float3 normal, float3 view, float pixel) {
    static const float FINEST = 0.0035;
    float facing = dot(normal, frame->lightDirection);
    if (facing <= 0.0) return float3(0.0);
    if (pixel > 0.05) return float3(0.0);
    float3 middle = normalize(view + frame->lightDirection);
    float level = log2(max(pixel * 1.3, FINEST));
    float base = floor(level);
    float3 sum = float3(0.0);
    for (int octave = 0; octave < 2; octave++) {
        float size = exp2(base + float(octave));
        float share = octave == 0 ? 1.0 - (level - base) : level - base;
        float3 grid = position / size;
        float3 cell = floor(grid);
        float3 wrapped = cell - floor(cell / 4096.0) * 4096.0;
        float3 seed = float3(hash31(wrapped + 0.37), hash31(wrapped.yzx + 19.1), hash31(wrapped.zxy + 47.7));
        float3 facet = normalize(normal * 0.75 + (seed - 0.5) * 1.5);
        float flash = smoothstep(0.994, 1.0, dot(facet, middle));
        if (flash <= 0.0) continue;
        float3 away = grid - cell - 0.5;
        float body = saturate(1.6 - dot(away, away) * 5.0);
        float3 hue = lerp(float3(1.0), 0.55 + 0.75 * cos(6.2832 * (seed.x * 3.0 + float3(0.0, 0.33, 0.67))), 0.35);
        sum += max(hue, 0.0) * (flash * body * share);
    }
    float far = 1.0 / (1.0 + pixel * pixel * 9000.0);
    float fuzz = pow(1.0 - saturate(dot(normal, view)), 3.0) * 0.05 + 0.035 * (1.0 - facing);
    return sum * (13.0 * far * smoothstep(0.0, 0.25, facing)) + fuzz * smoothstep(0.0, 0.12, facing) * float3(0.92, 0.96, 1.0);
}

#endif
