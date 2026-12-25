#ifndef THRUST_RAIN
#define THRUST_RAIN
#include "sky.slang"
#include "sampling.slang"

struct CellWalk {
    float2 cell;
    float2 next;
    float2 stride;
    float2 heading;

    __init(float2 start, float2 direction) {
        cell = floor(start);
        heading = select(direction >= 0.0, float2(1.0), float2(-1.0));
        stride = 1.0 / max(abs(direction), 1e-5);
        next = select(heading > 0.0, cell + 1.0 - start, start - cell) * stride;
    }

    [mutating] float advance() {
        float travelled = min(next.x, next.y);
        if (next.x < next.y) {
            next.x += stride.x;
            cell.x += heading.x;
        } else {
            next.y += stride.y;
            cell.y += heading.y;
        }
        return travelled;
    }
}

static const uint BLOCK = 4;
static const uint BLOCKS = 4;
static const uint RAIN_LAYERS = 2;
static const uint SNOW_LAYERS = 3;
static const uint HELD = 8;
static const uint RAIN_JOBS = BLOCKS * SNOW_LAYERS;
static const uint JOBS = RAIN_JOBS + BLOCKS * RAIN_LAYERS;
static const float BLOCK_REACH = 2.13;

struct Layer {
    float size;
    float2 span;
    int steps;
    float strength;
}

static const Layer RAIN[RAIN_LAYERS] = { { 0.24, float2(0.45, 4.5), 20, 0.6 }, { 0.62, float2(3.2, 17.0), 24, 1.1 } };
static const Layer SNOW[SNOW_LAYERS] = { { 0.17, float2(0.35, 2.6), 22, 0.75 }, { 0.42, float2(1.9, 9.0), 26, 1.0 }, { 1.1, float2(7.0, 30.0), 28, 1.25 } };

groupshared float4 held[JOBS * HELD];
groupshared uint heldCount[JOBS];

void hold(uint job, float4 item) {
    uint slot = heldCount[job];
    if (slot >= HELD) return;
    held[job * HELD + slot] = item;
    heldCount[job] = slot + 1;
}

float pixelSpread(Frame* frame) {
    return 2.0 * frame->tanY / float(frame->outputSize.y);
}

float2 rainSlant(Frame* frame) {
    return frame->windHeading * frame->wind * 0.13;
}

static const float DROP_RADIUS = 0.0011;

void findDrops(Frame* frame, uint job, float3 direction, float distance, Layer layer) {
    float pixel = pixelSpread(frame);
    float3 eye = anchored(frame->eye);
    float2 slant = rainSlant(frame);
    float2 origin = eye.xz + slant * eye.y;
    float2 heading = direction.xz + slant * direction.y;
    heading += float2(1e-4, 1.3e-4);
    float squared = dot(heading, heading);
    float reach = min(layer.span.y, distance);
    CellWalk walk = CellWalk((origin + heading * layer.span.x) / layer.size, heading / layer.size);
    float travelled = 0.0;
    for (int i = 0; i < layer.steps && layer.span.x + travelled < reach; i++) {
        float2 cell = walk.cell;
        travelled = walk.advance();
        float seed = hash21(cell + layer.size * 71.0);
        float2 center = (cell + 0.1 + 0.8 * float2(seed, hash21(cell + 57.3))) * layer.size;
        float along = dot(center - origin, heading) / squared;
        if (along <= layer.span.x * 0.95 || along >= reach * 1.05) continue;
        float radius = max(DROP_RADIUS, pixel * along * 0.75) + pixel * along * BLOCK_REACH;
        if (length(origin + heading * along - center) < radius) hold(job, float4(center - origin, seed, 0.0));
    }
}

float fallingDrops(Frame* frame, uint job, float3 direction, float distance, Layer layer) {
    static const float PERIOD = 2.1;
    uint count = heldCount[job];
    if (count == 0) return 0.0;
    float pixel = pixelSpread(frame);
    float2 heading = direction.xz + rainSlant(frame) * direction.y + float2(1e-4, 1.3e-4);
    float squared = dot(heading, heading);
    float2 span = layer.span;
    float reach = min(span.y, distance);
    float sum = 0.0;
    for (uint i = 0; i < count; i++) {
        float4 item = held[job * HELD + i];
        float seed = item.z;
        float along = dot(item.xy, heading) / squared;
        if (along <= span.x || along >= reach) continue;
        float radius = max(DROP_RADIUS, pixel * along * 0.75);
        float cover = 1.0 - length(heading * along - item.xy) / radius;
        if (cover <= 0.0) continue;
        float height = frame->eye.y + direction.y * along;
        float fall = (height - frame->home.y + frame->time * lerp(7.4, 9.2, frac(seed * 17.0))) / PERIOD + seed * 91.0;
        float drop = hash21(float2(floor(fall), seed * 311.0));
        if (drop > 0.35 + 0.65 * frame->rain) continue;
        float part = frac(fall) * PERIOD;
        float streak = lerp(0.1, 0.24, drop);
        float shape = smoothstep(0.0, 0.03, part) * smoothstep(streak, streak * 0.35, part);
        if (shape <= 0.0) continue;
        float2 there = frame->eye.xz + direction.xz * along;
        shape *= smoothstep(span.x, span.x * 1.5, along) * smoothstep(span.y, span.y * 0.65, along);
        sum += shape * cover * sqrt(DROP_RADIUS / radius) * openToSky(frame, float3(there.x, height, there.y));
    }
    return sum;
}

void findFlakes(Frame* frame, uint job, float3 direction, float distance, Layer layer) {
    static const float PERIOD = 0.55;
    float pixel = pixelSpread(frame);
    float time = frame->time;
    float3 eye = anchored(frame->eye);
    float2 origin = eye.xz - frame->windHeading * (time * (0.25 + frame->wind * 2.4));
    float2 heading = direction.xz + float2(1e-4, 1.3e-4);
    float squared = dot(heading, heading);
    float size = layer.size;
    float reach = min(layer.span.y, distance);
    CellWalk walk = CellWalk((origin + heading * layer.span.x) / size, heading / size);
    float travelled = 0.0;
    for (int i = 0; i < layer.steps && layer.span.x + travelled < reach; i++) {
        float2 cell = walk.cell;
        travelled = walk.advance();
        float seed = hash21(cell + size * 71.0);
        float other = hash21(cell + 57.3);
        float2 center = (cell + 0.25 + 0.5 * float2(seed, other)) * size;
        float along = dot(center - origin, heading) / squared;
        if (along <= layer.span.x * 0.95 || along >= reach * 1.05) continue;
        float speed = lerp(0.75, 1.35, other);
        float height = eye.y + direction.y * along + time * speed + seed * 91.0;
        float slot = floor(height / PERIOD);
        float pick = hash21(float2(slot, seed * 311.0));
        if (pick > 0.92 * frame->snowfall) continue;
        float twist = slot * 2.4 + seed * 40.0;
        center += float2(sin(time * (1.1 + pick) + twist), cos(time * (0.9 + other) + twist)) * size * 0.17;
        float level = (slot + 0.25 + 0.5 * frac(pick * 37.0)) * PERIOD - time * speed - seed * 91.0;
        float3 away = float3(center.x - origin.x, level - eye.y, center.y - origin.y);
        float depth = dot(away, direction);
        if (depth <= layer.span.x * 0.95 || depth >= reach * 1.05) continue;
        float flake = lerp(0.0022, 0.0052, frac(pick * 91.0));
        float radius = max(flake, pixel * depth * 0.85) + pixel * depth * BLOCK_REACH;
        if (length(away - direction * depth) < radius) hold(job, float4(away, flake));
    }
}

float driftingFlakes(Frame* frame, uint job, float3 direction, float distance, Layer layer) {
    uint count = heldCount[job];
    if (count == 0) return 0.0;
    float pixel = pixelSpread(frame);
    float2 span = layer.span;
    float reach = min(span.y, distance);
    float sum = 0.0;
    for (uint i = 0; i < count; i++) {
        float3 away = held[job * HELD + i].xyz;
        float flake = held[job * HELD + i].w;
        float depth = dot(away, direction);
        if (depth <= span.x || depth >= reach) continue;
        float radius = max(flake, pixel * depth * 0.85);
        float gap = length(away - direction * depth) / radius;
        if (gap >= 1.0) continue;
        float shape = (1.0 - gap * gap) * (flake * flake) / (radius * radius);
        shape *= smoothstep(span.x, span.x * 1.6, depth) * smoothstep(span.y, span.y * 0.7, depth);
        sum += shape * openToSky(frame, frame->eye + away);
    }
    return sum;
}

float farthestDepth(Frame* frame, uint2 corner) {
    float far = 0.0;
    for (uint i = 0; i < 4; i++) {
        float2 uv = (float2(corner + uint2(i & 1, i >> 1) * (BLOCK - 1)) + 0.5) / float2(frame->outputSize);
        far = max(far, images[frame->depth][min(uint2(uv * float2(frame->size)), frame->size - 1)].r);
    }
    return far;
}

void findPrecipitation(Frame* frame, uint2 group, uint thread) {
    if (thread >= JOBS) return;
    heldCount[thread] = 0;
    if (frame->parallel != 0) return;
    uint block = thread % BLOCKS;
    uint layer = thread / BLOCKS;
    uint2 corner = group * 8 + uint2(block & 1, block >> 1) * BLOCK;
    float3 direction = primaryDirection(frame, (float2(corner) + 0.5 * BLOCK) / float2(frame->outputSize));
    float distance = farthestDepth(frame, corner);
    if (thread < RAIN_JOBS) {
        if (frame->snowfall > 0.0) findFlakes(frame, thread, direction, distance, SNOW[layer]);
    } else if (frame->rain > 0.0) {
        findDrops(frame, thread, direction, distance, RAIN[layer - SNOW_LAYERS]);
    }
}

uint precipitationBlock(uint2 pixel) {
    uint2 place = (pixel & 7) / BLOCK;
    return place.y * 2 + place.x;
}

float splashDrops(Frame* frame, float3 direction, float distance, float3 normal, float pixel) {
    if (distance > 15.0 || normal.y < 0.7) return 0.0;
    static const float SIZE = 0.17;
    static const float LIFE = 0.24;
    float3 eye = anchored(frame->eye);
    float3 ground = eye + direction * distance;
    float open = openToSky(frame, frame->eye + direction * distance + float3(0.0, 0.12, 0.0));
    if (open < 0.05) return 0.0;
    float back = min(0.09 / max(-dot(direction, normal), 0.1), min(0.8, distance * 0.5));
    float start = distance - back;
    float3 from = eye + direction * start;
    CellWalk walk = CellWalk(from.xz / SIZE, direction.xz / SIZE + 1e-4);
    float sum = 0.0;
    float travelled = 0.0;
    for (int i = 0; i < 7 && travelled < back + 0.05; i++) {
        float2 cell = walk.cell;
        travelled = walk.advance();
        float clock = frame->time * 2.3 + hash21(cell + 3.1) * 9.0;
        float2 seed = cell + floor(clock) * 1.9;
        float age = frac(clock) / (2.3 * LIFE);
        if (age >= 1.0 || hash21(seed + 8.8) > 0.62 * frame->rain) continue;
        float chance = hash21(seed + 21.0);
        float2 center = (cell + 0.2 + 0.6 * float2(chance, hash21(seed + 5.3))) * SIZE;
        float2 offset = center - ground.xz;
        float level = ground.y - dot(offset, normal.xz) / normal.y;
        float time = age * LIFE;
        for (int drop = 0; drop < 6; drop++) {
            float pick = frac(chance * 37.0 + float(drop) * 0.618);
            float turn = (float(drop) + pick) * 1.0472;
            float rise = lerp(0.55, 1.15, pick) * lerp(0.7, 1.15, chance);
            float height = rise * time - 4.9 * time * time;
            if (height < 0.0) continue;
            float2 spread = float2(cos(turn), sin(turn)) * (0.006 + time * lerp(0.16, 0.42, frac(pick * 7.0)));
            float3 away = float3(center.x + spread.x, level + height, center.y + spread.y) - eye;
            float along = dot(away, direction);
            float radius = max(0.0017, pixel * along * 0.8);
            float cover = saturate(1.0 - length(away - direction * along) / radius);
            sum += cover * (0.0017 / radius) * (1.0 - age * age);
        }
        float3 burst = float3(center.x, level + 0.004, center.y) - frame->eye;
        float along = dot(burst, direction);
        float radius = 0.006 + time * 0.09;
        float puff = saturate(1.0 - length(burst - direction * along) / radius);
        sum += puff * puff * (1.0 - age) * (1.0 - age) * 0.16;
    }
    return sum * open * smoothstep(15.0, 9.0, distance);
}

float3 rainLight(Frame* frame, uint2 inner, uint2 place, float2 uv, float3 direction, float distance) {
    float pixel = pixelSpread(frame);
    uint block = precipitationBlock(place);
    float drops = 0.0;
    for (uint i = 0; i < RAIN_LAYERS; i++) drops += fallingDrops(frame, RAIN_JOBS + i * BLOCKS + block, direction, distance, RAIN[i]) * RAIN[i].strength;
    float splashes = 0.0;
    if (distance < 15.0) splashes = splashDrops(frame, direction, distance, decodeOct(images[frame->normals][inner].zw), pixel);
    if (drops + splashes <= 0.0) return float3(0.0);
    float3 sky = skyRadiance(frame, float3(0.0, 1.0, 0.0), 5.415);
    float3 near = textures[frame->resolved].SampleLevel(samplers[1], uv, 5.0).rgb;
    return ((sky * 0.55 + near * 0.6) * drops * 0.55 + (sky * 0.5 + near * 0.8) * splashes * 1.25) * frame->rain;
}

float nearSegment(float3 direction, float3 a, float3 b, out float along) {
    float3 step = b - a;
    float3 flat = step - direction * dot(step, direction);
    float3 start = a - direction * dot(a, direction);
    float t = saturate(-dot(start, flat) / max(dot(flat, flat), 1e-9));
    along = dot(a + step * t, direction);
    return length(start + flat * t);
}

float flungWater(Frame* frame, Splash splash, float3 direction, float distance, float pixel) {
    static const float BLUR = 0.011;
    static const int DROPS = 64;
    float size = splash.strength;
    float life = 0.56 * size;
    float age = frame->time - splash.time;
    if (size <= 0.0 || age < 0.0 || age > life) return 0.0;
    float3 middle = float3(splash.place.x, splash.height, splash.place.y) - frame->eye;
    float3 bulk = middle + float3(0.0, 0.16 * size * size, 0.0);
    float bound = 0.25 + 0.75 * size * max(size, 0.6);
    float nearest = dot(bulk, direction);
    if (length(bulk - direction * nearest) > bound || nearest < -bound || nearest > distance + bound) return 0.0;
    float sum = 0.0;
    for (int item = 0; item < DROPS; item++) {
        float2 seed = float2(float(item) * 7.31, splash.seed * 91.0);
        float pick = hash21(seed);
        float other = hash21(seed + 17.7);
        float turn = (float(item) + pick) * 2.39996;
        float2 out = float2(cos(turn), sin(turn));
        float rise = lerp(0.7, 2.5, pick * pick) * size;
        float speed = lerp(0.35, 1.35, other) * size;
        float2 drift = out * speed + splash.drift;
        float before = max(age - BLUR, 0.0);
        float height = rise * age - 4.9 * age * age;
        if (height < 0.0) continue;
        float3 root = middle + float3(out.x, 0.0, out.y) * (0.07 * size);
        float3 now = root + float3(drift.x * age, height, drift.y * age);
        float3 last = root + float3(drift.x * before, rise * before - 4.9 * before * before, drift.y * before);
        float along;
        float gap = nearSegment(direction, last, now, along);
        if (along < 0.05 || along > distance + 0.03) continue;
        float drop = lerp(0.002, 0.0058, pow(hash21(seed + 41.0), 2.0)) * sqrt(size);
        float radius = max(drop, pixel * along * 0.8);
        sum += saturate((1.0 - gap / radius) * 1.6) * (drop / radius);
    }
    float open = age / (0.2 * size);
    if (open < 1.0) {
        float3 hit = direction * ((middle.y + 0.012) / min(direction.y, -1e-3));
        float2 away = hit.xz - middle.xz;
        float ring = length(away) - (0.09 + open * 0.13) * size;
        float ragged = valueNoise(float2(atan2(away.y, away.x) * 7.0, splash.seed * 50.0));
        sum += exp(-ring * ring * 2600.0 / size) * (1.0 - open) * ragged * 0.45 / max(size, 1.0);
    }
    return sum * smoothstep(life, life * 0.6, age);
}

float3 fallingSnow(Frame* frame, uint2 place, float2 uv, float3 direction, float distance) {
    uint block = precipitationBlock(place);
    float flakes = 0.0;
    for (uint i = 0; i < SNOW_LAYERS; i++) flakes += driftingFlakes(frame, i * BLOCKS + block, direction, distance, SNOW[i]) * SNOW[i].strength;
    if (flakes <= 0.0) return float3(0.0);
    float3 sky = skyRadiance(frame, float3(0.0, 1.0, 0.0), 5.415);
    float3 near = textures[frame->resolved].SampleLevel(samplers[1], uv, 5.0).rgb;
    float mu = dot(direction, frame->lightDirection);
    float3 sun = frame->lightColor * (0.05 + 0.2 * pow(saturate(mu), 6.0));
    return (sky * 0.75 + near * 0.35 + sun) * min(flakes, 1.2);
}

float3 splashLight(Frame* frame, float2 uv, float3 direction, float distance) {
    if (frame->tracks == nullptr) return float3(0.0);
    Tracks* tracks = frame->tracks;
    float pixel = pixelSpread(frame);
    float drops = 0.0;
    for (uint i = 0; i < SPLASHES; i++) drops += flungWater(frame, tracks->splashes[i], direction, distance, pixel);
    if (drops <= 0.0) return float3(0.0);
    float3 sky = skyRadiance(frame, float3(0.0, 1.0, 0.0), 5.415);
    float3 near = textures[frame->resolved].SampleLevel(samplers[1], uv, 5.0).rgb;
    return (sky * 0.75 + near * 0.8) * min(drops, 1.4);
}

#endif
