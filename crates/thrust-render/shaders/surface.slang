#ifndef THRUST_SURFACE
#define THRUST_SURFACE
#include "sky.slang"
#include "sampling.slang"
#include "sea_common.slang"
#include "tracks.slang"
#include "ripples_common.slang"
#include "snow.slang"

struct Surface {
    float depth;
    float foam;
    float3 position;
    float3 place;
    float3 normal;
    float3 smooth;
    float3 shading;
    float3 albedo;
    float roughness;
    float metal;
    float mirror;
    float3 emission;
    float occlusion;
    uint flags;
    uint finish;
    float soil;
    float snow;
    float ruts;
    bool water;
    float3 body;
    float coat;
    float sheen;
};

float2 rainRings(Frame* frame, float2 p) {
    float near = saturate(1.6 - length(p - anchored(frame->eye).xz) * 0.07);
    float2 slope = float2(0.0);
    if (near <= 0.0) return slope;
    for (int layer = 0; layer < 4; layer++) {
        float size = 0.46 - float(layer) * 0.07;
        float2 grid = p / size + float(layer) * 17.7;
        float2 cell = floor(grid);
        float clock = frame->time * 1.35 + hash21(cell + 11.0) * 7.0;
        float2 seed = cell + floor(clock) * 3.7;
        if (hash21(seed + 2.9) > 0.35 + 0.5 * frame->rain) continue;
        float2 center = 0.36 + 0.28 * float2(hash21(seed), hash21(seed + 5.3));
        float2 offset = (grid - cell - center) * size;
        float radius = length(offset);
        float age = clock - floor(clock);
        float front = radius - age * 0.17;
        float packet = exp(-front * front * 1500.0) * smoothstep(0.0, 0.06, age) * (1.0 - age) * (1.0 - age);
        slope += offset / max(radius, 1e-3) * (sin(front * 170.0) * packet);
    }
    return slope * (0.6 * near * frame->rain);
}

bool dripVisible(Frame* frame, float2 uv) {
    float column = floor(uv.x * 13.0);
    float seed = hash21(float2(column, 3.0));
    float across = abs(frac(uv.x * 13.0) - 0.5);
    float speed = 3.6 + seed;
    float fall = uv.y - frame->time * speed + seed * 23.0;
    float cell = floor(fall * 1.7);
    float alive = hash21(float2(column, cell));
    float along = frac(fall * 1.7);
    float amount = frame->rain * lerp(0.15, 1.0, step(0.72, seed));
    return alive < amount * 0.75 && along < 0.13 && across < 0.022 * smoothstep(0.0, 0.08, along) * smoothstep(0.13, 0.11, along);
}

void applyRain(Frame* frame, inout Surface surface) {
    float open = openToSky(frame, surface.position + surface.normal * 0.15);
    float level = saturate(surface.normal.y * 1.5);
    float exposed = frame->wetness * open * lerp(0.4, 1.0, level);
    bool leafy = has(surface.flags, FLAG_LEAFY);
    float soft = leafy ? 1.0 : surface.soil;
    surface.albedo *= lerp(1.0, lerp(0.62, 0.8, soft), exposed);
    surface.roughness = lerp(surface.roughness, surface.roughness * 0.45, exposed * lerp(1.0, 0.3, soft));
}

void applyWater(Frame* frame, inout Surface surface, float height, float2 uv) {
    float2 p = surface.place.xz;
    float open = openToSky(frame, surface.position + float3(0.0, 0.1, 0.0));
    float level = (fbm(p * 0.21 + 3.7, 3) - 0.53) * 4.0;
    float flat = smoothstep(0.9925, 0.9995, surface.smooth.y);
    float depth = level + 0.2 + frame->wetness * 0.4 * open - height * 0.75;
    float damp = saturate(depth * 0.9 + 0.75);
    float inside = smoothstep(0.7, 0.1, uv.x) * (1.0 - surface.soil);
    float cover = smoothstep(0.0, 0.09, depth) * flat * inside;
    float edge = smoothstep(-1.3, -0.45, uv.x + (valueNoise(p * 1.7) - 0.5) * 0.7);
    float stream = edge * frame->wetness * open * smoothstep(0.75, 0.35, height) * (1.0 - flat * 0.5) * inside;
    float damped = max(damp, frame->wetness * open) * inside;
    surface.albedo *= lerp(1.0, 0.55, damped);
    surface.roughness = lerp(surface.roughness, surface.roughness * 0.5, damped);
    float2 slope = float2(cos(dot(p, float2(3.1, 1.7)) + frame->time * 1.3), cos(dot(p, float2(-2.3, 4.1)) + frame->time * 1.7)) * 0.003;
    if (frame->rain > 0.0) slope += rainRings(frame, p) * open * cover;
    if (cover > 0.0) slope += splashRings(frame, surface.position.xz) * cover;
    float flow = valueNoise(float2(uv.x * 14.0, uv.y * 3.0 - frame->time * 2.6)) - 0.5;
    float ripple = valueNoise(float2(uv.x * 9.0 + 7.0, uv.y * 7.0 - frame->time * 3.4)) - 0.5;
    float3 still = normalize(float3(-slope.x, 1.0, -slope.y));
    float3 running = normalize(surface.smooth + float3(flow, 0.0, ripple) * 0.22);
    float3 target = normalize(lerp(running, still, cover));
    float wet = max(cover, stream * 0.85);
    surface.shading = normalize(lerp(surface.shading, target, wet));
    surface.roughness = lerp(surface.roughness, cover > stream ? 0.02 : 0.07, wet);
    surface.albedo *= lerp(1.0, 0.7, wet);
    surface.occlusion = lerp(surface.occlusion, 1.0, wet);
    surface.water = wet > 0.5;
}

void applyWear(Frame* frame, inout Surface surface, float3 paint, float base) {
    float3 p = surface.place;
    float3 side = normalize(cross(float3(0.0, 1.0, 0.0), surface.normal) + float3(1e-4, 0.0, 0.0));
    float along = dot(p, side);
    float height = p.y - base;
    float wall = 1.0 - saturate(abs(surface.normal.y) * 2.0);
    float broad = fbm(float2(along * 0.55, p.y * 0.4) + base * 7.0, 3);
    if (has(surface.flags, FLAG_PAINT)) {
        float grain = valueNoise(float2(along * 26.0, p.y * 1.3)) * 0.6 + valueNoise(float2(along * 7.0, p.y * 5.0)) * 0.4;
        float worn = smoothstep(0.55, 0.78, grain * 0.62 + broad * 0.42 + 0.2 * saturate(0.8 - height));
        float3 bare = surface.albedo / max(paint, 0.05) * 0.85;
        surface.albedo = lerp(surface.albedo * lerp(0.72, 1.18, broad), bare, worn * 0.75);
        surface.roughness = lerp(surface.roughness, 0.95, worn);
    }
    float streak = smoothstep(0.5, 0.85, fbm(float2(along * 5.0, p.y * 0.22 + base), 3)) * wall;
    float soil = smoothstep(1.5, 0.0, height + (broad - 0.5) * 1.6);
    surface.albedo *= lerp(1.0, 0.55, streak * 0.7);
    surface.albedo = lerp(surface.albedo, float3(0.045, 0.036, 0.024), soil * 0.6);
    float damp = saturate(surface.normal.y * 0.5 - surface.normal.z * 0.5 + 0.3) * (0.35 + soil + saturate(surface.normal.y) * 0.3);
    float moss = smoothstep(0.62, 0.8, fbm(float2(along, p.y + p.x * 0.3) * 1.9 + 4.0, 4) * 0.8 + damp * 0.28) * lerp(1.0, 0.3, smoothstep(0.86, 0.97, surface.normal.y));
    moss *= lerp(1.0, smoothstep(1.3, 0.35, height + (broad - 0.5)), wall);
    if (moss > 0.0) {
        float near = saturate(1.6 - length(surface.position - frame->eye) * 0.08);
        float tufts = lerp(0.5, valueNoise3(p * 31.0) * 0.45 + valueNoise3(p * 83.0) * 0.55, near);
        float clumps = valueNoise3(p * 9.0);
        moss = saturate((moss * 1.5 - 1.05 + clumps * 0.6 + (tufts - 0.5) * 1.1) * lerp(1.1, 2.6, near)) * lerp(0.6, 1.0, moss);
        float3 pad = lerp(float3(0.016, 0.021, 0.007), float3(0.075, 0.08, 0.027), saturate(tufts * 0.8 + clumps * 0.35 - 0.1));
        surface.albedo = lerp(surface.albedo, pad, moss * 0.85);
        surface.metal *= 1.0 - moss;
        float3 rough = float3(valueNoise3(p * 60.0), 0.5, valueNoise3(p.zxy * 60.0)) - 0.5;
        surface.shading = normalize(surface.shading + rough * (moss * near * 0.7));
    }
    surface.roughness = lerp(surface.roughness, 0.97, max(moss, soil * 0.6));
}

void applyMoss(Frame* frame, inout Surface surface) {
    float3 p = surface.place;
    float3 n = surface.normal;
    float lumps = fbm(p.xz * 2.3 + p.y * 1.7, 4);
    float fuzz = valueNoise3(p * 95.0) * 0.6 + valueNoise3(p * 41.0) * 0.4;
    float cover = smoothstep(0.42, 0.62, saturate(n.y * 0.75 + 0.12) * 0.62 + lumps * 0.62 - 0.12);
    cover *= smoothstep(0.35, 0.9, p.y);
    float3 moss = lerp(float3(0.028, 0.048, 0.006), float3(0.13, 0.16, 0.022), saturate(fuzz * 0.75 + lumps * 0.5 - 0.15));
    float edge = smoothstep(0.0, 0.5, cover) * (1.0 - smoothstep(0.5, 1.0, cover));
    surface.albedo = lerp(surface.albedo * lerp(1.0, 0.6, edge), moss, cover);
    surface.metal = 0.0;
    surface.roughness = lerp(surface.roughness, 1.0, cover);
    float3 lumpy = normalize(lerp(surface.shading, n, 0.6) + (float3(valueNoise3(p * 60.0), 0.5, valueNoise3(p.zxy * 60.0)) - 0.5) * 0.9);
    surface.shading = normalize(lerp(surface.shading, lumpy, cover));
    surface.occlusion *= lerp(1.0, 0.55 + 0.45 * fuzz, cover);
}

void birchBark(inout Surface surface, float3 p) {
    float around = atan2(p.z, p.x);
    float marks = valueNoise(float2(around * 2.3 + p.y * 0.4, p.y * 31.0)) * 0.65 + valueNoise(float2(around * 5.0, p.y * 74.0)) * 0.35;
    float broad = valueNoise(float2(around * 1.1 + 5.0, p.y * 2.6));
    float dark = smoothstep(0.66, 0.78, marks + (broad - 0.5) * 0.35);
    float scars = smoothstep(0.72, 0.86, valueNoise(float2(around * 1.4 + 9.0, p.y * 5.0)));
    float foot = smoothstep(0.9, 0.1, p.y + (broad - 0.5) * 0.9);
    float3 paper = lerp(float3(0.62, 0.59, 0.54), float3(0.78, 0.76, 0.72), broad);
    surface.albedo = lerp(paper, float3(0.045, 0.038, 0.033), max(max(dark, scars), foot * 0.8));
}

float3 fallenGold(float seed) {
    float3 gold = lerp(float3(0.36, 0.26, 0.03), float3(0.31, 0.15, 0.025), saturate(seed * 2.0));
    return lerp(gold, float3(0.15, 0.075, 0.032), saturate(seed * 3.0 - 1.4));
}

float3 meadowTint(Frame* frame, float2 p) {
    float wide = fbm(p * 0.035 + 9.0, 3);
    float fine = valueNoise(p * 0.45);
    float3 green = lerp(float3(0.042, 0.066, 0.013), float3(0.085, 0.1, 0.021), fine);
    float3 straw = float3(0.16, 0.12, 0.045);
    float3 heather = float3(0.13, 0.045, 0.03);
    float3 color = lerp(green, straw, smoothstep(0.52, 0.72, wide + fine * 0.12) * 0.75);
    color = lerp(color, heather, smoothstep(0.6, 0.75, fbm(p * 0.06 + 40.0, 3)) * 0.6);
    return lerp(color, lerp(float3(0.15, 0.105, 0.032), float3(0.115, 0.058, 0.022), smoothstep(0.35, 0.65, wide)) * lerp(0.75, 1.2, fine), frame->autumn * 0.6);
}

float2 reliefOffset(Frame* frame, Material material, float2 uv, float3 view, float3 alongU, float3 alongV, float3 normal, float lod) {
    if (material.height == NO_TEXTURE) return float2(0.0);
    float3 local = float3(dot(view, alongU) / max(dot(alongU, alongU), 1e-9), dot(view, alongV) / max(dot(alongV, alongV), 1e-9),
                          max(-dot(view, normal), 0.18));
    const float DEPTH = INTERIOR ? frame->interior.relief : 0.085;
    const int STEPS = closeUp ? 64 : INTERIOR ? 14 : 22;
    float2 stride = local.xy / local.z * DEPTH / STEPS;
    float level = 1.0;
    float2 current = uv;
    float height = 1.0;
    float before = 1.0;
    for (int i = 0; i < STEPS; i++) {
        height = sampleMap(material.height, current, lod).r;
        if (height >= level) break;
        before = height;
        current += stride;
        level -= 1.0 / STEPS;
    }
    float after = height - level;
    float prior = level + 1.0 / STEPS - before;
    return current - uv - stride * saturate(after / max(after + prior, 1e-4));
}

float3 worldTexture(uint slot, float2 p, float meters, float cone, int axis = 1) {
    float lod = clamp(log2(max(cone, 1e-6) * 1024.0 / meters) - (closeUp ? 0.75 : 0.0), closeUp ? -4.0 : 0.0, 9.0);
    return samplePlanar(slot, p / meters, meters, lod, axis).rgb;
}

float2 worldTilt(uint slot, float2 p, float meters, float cone) {
    return slot == NO_TEXTURE ? float2(0.0) : worldTexture(slot, p, meters, cone).rg * 2.0 - 1.0;
}

float3 wallTexture(uint slot, float3 p, float3 normal, float meters, float cone) {
    float3 w = pow(abs(normal), 4.0);
    w /= w.x + w.y + w.z;
    float3 color = float3(0.0);
    if (w.x > 0.02) color += worldTexture(slot, p.zy, meters, cone, 0) * w.x;
    if (w.y > 0.02) color += worldTexture(slot, p.xz, meters, cone) * w.y;
    if (w.z > 0.02) color += worldTexture(slot, p.xy, meters, cone, 2) * w.z;
    return color;
}

float barePatch(float2 p) {
    return smoothstep(0.66, 0.78, valueNoise(p * 0.13 + 140.0) * 0.75 + valueNoise(p * 0.47 + 60.0) * 0.25);
}

float heightBlend(float weight, float height) {
    return saturate((weight * 1.6 - 0.8 + height - 0.5) * 3.5 + 0.5);
}

float3 seaBody(float depth, float clear) {
    return lerp(float3(0.006, 0.026, 0.028), float3(0.014, 0.045, 0.036), exp(-depth * 0.45)) * (1.0 - clear);
}

float3 throughWater(Frame* frame, float3 bed, float3 body, float2 bottom, float depth, float path) {
    float2 q = bottom * 1.7;
    float2 bends = float2(valueNoise(q + frame->time * 0.5), valueNoise(q + 17.0 - frame->time * 0.4));
    float net = 1.0 - abs(valueNoise(q * 1.6 + bends * 1.5) * 2.0 - 1.0);
    bed *= 0.75 + 1.1 * pow(net, 7.0) * exp(-depth * 0.5);
    float3 kept = exp(-float3(0.5, 0.15, 0.18) * (path + depth));
    return bed * kept + body * seaBody(depth, exp(-path * 0.3));
}

float bubbles(float2 p) {
    float2 cell = floor(p);
    float nearest = 1.0;
    float second = 1.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float2 corner = cell + float2(x, y);
            float2 center = corner + 0.5 + (float2(hash21(corner), hash21(corner + 31.0)) - 0.5) * 0.85;
            float away = length(center - p);
            second = min(second, max(away, nearest));
            nearest = min(nearest, away);
        }
    }
    return 1.0 - smoothstep(0.0, 0.42, second - nearest);
}

float swashLevel(Frame* frame, float2 p) {
    float broad = valueNoise(p * 0.21) * 7.0;
    float surge = 0.5 + 0.5 * sin(frame->time * 0.75 + broad);
    float ragged = (fbm(p * 1.3 + 4.0, 3) - 0.5) * 0.07;
    return 0.02 + (0.03 + 0.04 * frame->wind) * surge * surge + ragged;
}

float swashFilm(Frame* frame, float2 p, float height, float splash) {
    float phase = (frame->time * 0.75 + valueNoise(p * 0.21) * 7.0) / (2.0 * PI) - 0.25;
    float dried = exp(-frac(phase) * 8.38 * 0.3);
    float reach = 0.05 + 0.04 * frame->wind + splash * (0.35 + 0.65 * frame->wind) * (0.45 + 1.1 * valueNoise(p * 5.0));
    return smoothstep(0.0, 0.07, reach * lerp(0.6, 1.0, dried) - height) * lerp(0.35, 1.0, dried);
}

float seaFoam(Frame* frame, float2 p, float depth, float cone) {
    if (depth > 1.3) return 0.0;
    float time = frame->time;
    float broad = valueNoise(p * 0.21) * 7.0;
    float reach = 0.09 + 0.07 * sin(time * 0.75 + broad);
    float edge = smoothstep(reach + 0.1, reach * 0.3, depth) * smoothstep(0.35, 0.65, valueNoise(p * 0.8 + time * 0.07));
    float roll = 0.5 + 0.5 * sin(depth * 8.0 + time * 0.75 + broad);
    float crest = pow(roll, 9.0) * smoothstep(1.2, 0.15, depth) * smoothstep(0.3, 0.6, fbm(p * 0.45 + time * 0.05, 3));
    float2 drift = p + float2(sin(time * 0.4 + p.y), cos(time * 0.33 + p.x)) * 0.05;
    float fine = saturate(1.5 - cone * 9.0);
    float2 warped = drift + (float2(fbm(drift * 2.3, 3), fbm(drift * 2.3 + 50.0, 3)) - 0.5) * 0.3;
    float cells = bubbles(warped * 9.0) * 0.2 + bubbles(warped * 21.0 + 9.0) * 0.45 + bubbles(drift * 47.0) * 0.45;
    float lace = lerp(0.45, cells, fine) * (0.3 + 1.5 * fbm(drift * 1.3, 4));
    float cover = saturate(edge * 0.95 + crest * 0.75);
    return smoothstep(1.0 - cover, 1.75 - cover, lace + cover * 0.2) * smoothstep(0.0, 0.3, cover) * 0.7;
}

float crestFoam(Frame* frame, float2 p, float crest, float cone) {
    if (crest <= 0.02) return 0.0;
    float cells = bubbles(p * 9.0) * 0.5 + bubbles(p * 23.0 + 5.0) * 0.5;
    float lace = lerp(0.4, cells, saturate(1.5 - cone * 9.0)) * (0.4 + 1.2 * fbm(p * 1.7, 3));
    return smoothstep(0.95 - crest, 1.6 - crest, lace + crest * 0.3) * 0.7;
}

static const float3 SAND = float3(0.32, 0.28, 0.2);

float3 seaBed(Frame* frame, uint index, float2 p, float depth, float3 direction, float2 slope, float cone) {
    float3 bent = refract(direction, normalize(float3(-slope.x, 1.0, -slope.y)), 0.75);
    float path = depth / max(-bent.y, 0.3);
    float2 bottom = p + bent.xz * path;
    float3 bed = SAND;
    if (index >= 4 && finished(frame->materials[index - 4].finish, FINISH_TEXTURED)) bed = worldTexture(frame->materials[index - 4].albedo, bottom, 2.1, cone);
    bed *= mirrorsScene(frame) ? 0.5 : 1.1;
    return throughWater(frame, bed, frame->materials[index].color, bottom, depth, path);
}

void shadeSea(Frame* frame, uint index, inout Surface surface, float depth, float cone, float3 direction) {
    float2 p = surface.place.xz;
    float2 here = surface.position.xz;
    float shelter = 0.35 + 0.65 * smoothstep(-1.0, 6.0, depth);
    float lost;
    float crest;
    float2 slope = waveSlope(frame, p, direction, cone, shelter, lost, crest);
    if (frame->rain > 0.0 && cone < 0.05) slope += rainRings(frame, p);
    if (cone < 0.05) slope += splashRings(frame, here);
    float churned;
    slope += rippleSlope(frame, here, cone, churned);
    surface.normal = float3(0.0, 1.0, 0.0);
    surface.shading = normalize(float3(-slope.x, 1.0, -slope.y));
    if (dot(surface.shading, direction) > -0.02) surface.shading = normalize(surface.shading - direction * (dot(surface.shading, direction) + 0.02));
    surface.roughness = 0.03 + sqrt(lost) * 1.25 + frame->rain * 0.05;
    surface.body = frame->materials[index].color;
    surface.depth = max(depth, 0.0);
    surface.albedo = depth < 7.0 ? seaBed(frame, index, p, surface.depth, direction, slope, cone) : surface.body * seaBody(depth, 0.0);
    surface.foam = max(seaFoam(frame, p, surface.depth, cone), crestFoam(frame, p, max(crest, churned * 1.1), cone));
    if (cone < 0.05) surface.foam = max(surface.foam, splashFoam(frame, here));
    surface.roughness = lerp(surface.roughness, 0.7, surface.foam * 0.8);
    surface.occlusion = 1.0;
    surface.water = true;
}

float3 throughStream(Frame* frame, float3 bed, float2 bottom, float depth, float path) {
    float2 q = bottom * 2.6;
    float2 bends = float2(valueNoise(q + frame->time * 0.9), valueNoise(q + 17.0 - frame->time * 0.8));
    float net = 1.0 - abs(valueNoise(q * 1.7 + bends * 1.6) * 2.0 - 1.0);
    bed *= 0.62 * (0.8 + 0.9 * pow(net, 6.0) * smoothstep(0.03, 0.2, depth) * (1.0 - 0.85 * frame->snow));
    float3 kept = exp(-float3(1.0, 0.72, 1.25) * (path + depth));
    return bed * kept + float3(0.017, 0.021, 0.011) * (1.0 - exp(-path * 1.6));
}

float streamRush(float2 q) {
    return smoothstep(0.42, 0.72, valueNoise(float2(q.x * 0.23 + 4.0, q.y * 0.085)) * 0.7 + valueNoise(q * float2(0.6, 0.27) + 31.0) * 0.3);
}

float streamHeight(Frame* frame, float2 q, float rush, float3 kept) {
    float t = frame->time;
    float bent = q.x + 0.35 * valueNoise(q * 0.7 + float2(0.0, -t * 0.25));
    float height = (valueNoise(float2(bent * 1.3, q.y * 0.55 - t * 0.38)) - 0.5) * 0.034 * kept.x;
    height += (valueNoise(float2(bent * 3.4 + 8.0, q.y * 1.5 - t * 1.05)) - 0.5) * lerp(0.0075, 0.021, rush) * kept.y;
    height += (valueNoise(float2(bent * 4.1 - q.y * 1.3, q.y * 3.9 + 5.0 - t * 0.7)) - 0.5) * lerp(0.0024, 0.013, rush) * kept.y;
    height += (valueNoise(float2(bent * 11.0, q.y * 6.5 - t * 4.2)) - 0.5) * lerp(0.0007, 0.0046, rush) * kept.z;
    height += (valueNoise(float2(bent * 23.0 + 3.0, q.y * 17.0 - t * 9.5)) - 0.5) * lerp(0.0001, 0.0015, rush) * kept.z;
    return height;
}

void shadeStream(Frame* frame, inout Surface surface, float2 q, float3 side, float3 along, float cone, float3 direction) {
    static const float APART = 0.02;
    float2 p = surface.place.xz;
    float2 here = surface.position.xz;
    float rush = streamRush(q);
    float3 kept = saturate(1.6 - cone * float3(1.5, 5.0, 22.0));
    float level = streamHeight(frame, q, rush, kept);
    float2 tilt = float2(streamHeight(frame, q + float2(APART, 0.0), rush, kept), streamHeight(frame, q + float2(0.0, APART), rush, kept)) - level;
    float3 rise = (normalize(side) * tilt.x + normalize(along) * tilt.y) / APART;
    float2 slope = rise.xz;
    if (frame->rain > 0.0 && cone < 0.05) slope += rainRings(frame, p);
    if (cone < 0.05) slope += splashRings(frame, here);
    surface.normal = surface.smooth;
    surface.shading = normalize(surface.smooth + float3(-slope.x, 0.0, -slope.y));
    if (dot(surface.shading, direction) > -0.02) surface.shading = normalize(surface.shading - direction * (dot(surface.shading, direction) + 0.02));
    float lost = dot(1.0 - kept, float3(0.03, 0.05, 0.06)) * lerp(0.5, 1.4, rush);
    surface.roughness = 0.025 + lost + frame->rain * 0.05;
    surface.depth = 0.5;
    surface.albedo = float3(0.017, 0.021, 0.011);
    float2 drift = float2(q.x, q.y - frame->time * 0.8);
    float2 torn = drift + 0.09 * float2(valueNoise(drift * 5.0), valueNoise(drift * 5.0 + 17.0)) + 0.03 * float2(valueNoise(drift * 19.0 + 3.0), valueNoise(drift * 19.0 + 29.0));
    float lace = bubbles(torn * 21.0) * 0.4 + bubbles(torn * 47.0 + 7.0) * 0.6;
    lace *= smoothstep(0.3, 0.75, valueNoise(torn * float2(6.0, 2.2) + 11.0));
    float streaks = valueNoise(float2(q.x * 5.0, drift.y * 0.9)) * valueNoise(float2(q.x * 1.7 + 9.0, drift.y * 0.35 + 3.0));
    surface.foam = smoothstep(0.5, 0.78, rush * 0.42 + streaks * 0.62) * lerp(0.5, lace, saturate(1.5 - cone * 12.0)) * 0.55;
    if (cone < 0.05) surface.foam = max(surface.foam, splashFoam(frame, here));
    surface.roughness = lerp(surface.roughness, 0.7, surface.foam * 0.8);
    surface.occlusion = 1.0;
    surface.water = true;
}

#endif
