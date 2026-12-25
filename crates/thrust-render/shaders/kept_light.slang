#ifndef THRUST_KEPT_LIGHT
#define THRUST_KEPT_LIGHT
#include "gather.slang"

static const uint KEPT_CELLS = 65536;
static const uint KEPT_PROBES = 4;
static const uint KEPT_AGE = 600;
static const uint KEPT_ENOUGH = 32;
static const float KEPT_SAMPLES = 48.0;
static const float KEPT_SIZE = 0.25;
static const float KEPT_NEAR = 8.0;
static const float KEPT_RENEWED = 0.08;
static const uint NO_CELL = 0xffffffff;

struct KeptPlace {
    int3 corner;
    uint face;
    uint2 along;
    float2 part;

    __init(Frame* frame, float3 position, float3 normal, float pick) {
        float3 share = normal * normal;
        uint axis = pick < share.x ? 0 : pick < share.x + share.y ? 1 : 2;
        uint level = uint(max(log2(length(position - frame->eye) / KEPT_NEAR), 0.0));
        float size = KEPT_SIZE * float(1u << min(level, 8u));
        along = uint2((axis + 1) % 3, (axis + 2) % 3);
        float3 place = anchored(position) / size;
        float3 low = floor(place - 0.5);
        part = float2(place[along.x] - 0.5 - low[along.x], place[along.y] - 0.5 - low[along.y]);
        low[axis] = floor(place[axis] + sign(normal[axis]) * 0.25);
        corner = int3(low);
        face = (axis * 2 + (normal[axis] < 0.0 ? 1 : 0)) + level * 8;
    }

    float weight(uint index) {
        float2 share = float2((index & 1) != 0 ? part.x : 1.0 - part.x, (index >> 1) != 0 ? part.y : 1.0 - part.y);
        return share.x * share.y;
    }

    uint2 key(uint index) {
        int3 cell = corner;
        cell[along.x] += int(index & 1);
        cell[along.y] += int(index >> 1);
        uint3 mixed = uint3(cell) * uint3(73856093u, 19349663u, 83492791u);
        uint first = mixed.x ^ mixed.y ^ mixed.z ^ (face * 2654435761u);
        first = (first ^ (first >> 16)) * 0x45d9f3bu;
        first = (first ^ (first >> 16)) * 0x45d9f3bu;
        uint3 other = uint3(cell) * uint3(2246822519u, 3266489917u, 668265263u);
        uint second = (other.x + (other.y ^ (other.z >> 7)) + face * 374761393u) | 1u;
        return uint2((first ^ (first >> 16)) & (KEPT_CELLS - 1), second);
    }
}

float4 openCell(LightCell cell) {
    return float4(f16tof32(cell.light.x), f16tof32(cell.light.x >> 16), f16tof32(cell.light.y), float(cell.light.y >> 16));
}

uint findCell(Frame* frame, uint2 key) {
    for (uint i = 0; i < KEPT_PROBES; i++) {
        uint slot = (key.x + i) & (KEPT_CELLS - 1);
        if (frame->keptLight[slot].key == key.y) return slot;
    }
    return NO_CELL;
}

float4 readLight(Frame* frame, KeptPlace place) {
    float4 sum = float4(0.0);
    float least = 1e9;
    for (uint i = 0; i < 4; i++) {
        float share = place.weight(i);
        if (share < 0.004) continue;
        uint slot = findCell(frame, place.key(i));
        float4 found = slot == NO_CELL ? float4(0.0) : openCell(frame->keptLight[slot]);
        least = min(least, found.a);
        float weight = share * min(found.a, 16.0);
        sum += float4(found.rgb * weight, weight);
    }
    return float4(sum.a > 0.0 ? sum.rgb / sum.a : float3(0.0), sum.a > 0.0 ? least : 0.0);
}

void addLight(Frame* frame, uint2 key, float3 light) {
    uint slot = findCell(frame, key);
    float4 old = float4(0.0);
    if (slot != NO_CELL) {
        old = openCell(frame->keptLight[slot]);
    } else {
        uint oldest = 0;
        for (uint i = 0; i < KEPT_PROBES; i++) {
            uint tried = (key.x + i) & (KEPT_CELLS - 1);
            LightCell cell = frame->keptLight[tried];
            uint age = cell.key == 0 ? 0xffffffff : frame->index - cell.stamp;
            if (age > oldest) {
                oldest = age;
                slot = tried;
            }
        }
        if (oldest < KEPT_AGE) return;
    }
    float count = min(old.a + 1.0, KEPT_SAMPLES);
    float3 mean = lerp(old.rgb, light, 1.0 / count);
    LightCell cell;
    cell.key = key.y;
    cell.stamp = frame->index;
    cell.light = uint2(f32tof16(mean.r) | (f32tof16(mean.g) << 16), f32tof16(mean.b) | (uint(count) << 16));
    frame->keptLight[slot] = cell;
}

float3 arrivingLight(Frame* frame, Surface surface, inout Random random) {
    float3 direction = cosineDirection(surface.normal, random.next2());
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.05);
    if (!hit.valid) return skyRadiance(frame, direction, 5.0);
    Surface next = struckSurface(frame, hit, origin, direction, 0.1);
    bool seen;
    float3 last = cachedIndirect(frame, next, seen);
    if (!seen) {
        float4 kept = readLight(frame, KeptPlace(frame, next.position, next.normal, random.next()));
        last = kept.a > 0.0 ? kept.rgb : float3(0.0);
    }
    float3 light = shadeSecondary(frame, next, last);
    if (!seen) light += secondLamps(frame, next, next.normal, 1.0, random);
    float limit = 4.0 / max(frame->exposure[0], 1e-3);
    return light * min(1.0, limit / max(luminance(light), 1e-6));
}

float3 seenLamps(Frame* frame, Surface surface, float3 normal, uint rays, inout Random random) {
    float3 sum = float3(0.0);
    float3 total = float3(0.0);
    float3 weights = float3(0.0);
    uint3 chosen = uint3(NO_LAMP);
    float3 direction;
    float distance;
    uint node = 0;
    uint turn = 0;
    for (uint lamp = nextLamp(frame, surface.position, node); lamp != NO_LAMP; lamp = nextLamp(frame, surface.position, node)) {
        float3 value = lampIrradiance(frame, lamp, surface.position, normal, false, direction, distance);
        if ((frame->lights[lamp].flags & LAMP_NIGHT) != 0) {
            sum += value;
            continue;
        }
        float weight = luminance(value);
        if (weight <= 0.0) continue;
        total[turn] += weight;
        if (random.next() * total[turn] < weight) {
            chosen[turn] = lamp;
            weights[turn] = weight;
        }
        turn = (turn + 1) % rays;
    }
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    float least = 0.01 * (total.x + total.y + total.z);
    for (uint i = 0; i < rays; i++) {
        if (weights[i] <= 1e-6 || total[i] < least) continue;
        float3 value = lampSample(frame, chosen[i], surface.position, origin, normal, false, random, direction, distance);
        sum += value * (traceVisibility(frame, origin, direction, max(distance, 0.0)) * total[i] / weights[i]);
    }
    return surface.albedo * sum;
}

bool renewsLight(Frame* frame, uint2 pixel) {
    Random random = Random(pixel / 8, frame->index, 61);
    return random.next() < KEPT_RENEWED;
}

float3 keptLight(Frame* frame, Surface surface, bool renews, inout Random random) {
    KeptPlace place = KeptPlace(frame, surface.position, surface.normal, random.next());
    float4 kept = readLight(frame, place);
    if (kept.a >= float(KEPT_ENOUGH) && !renews) return kept.rgb;
    float3 light = arrivingLight(frame, surface, random);
    uint corner = (random.next() < place.part.x ? 1 : 0) + (random.next() < place.part.y ? 2 : 0);
    addLight(frame, place.key(corner), light);
    return kept.a > 0.0 ? kept.rgb : light;
}

#endif
