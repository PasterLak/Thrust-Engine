#ifndef THRUST_LIGHTS
#define THRUST_LIGHTS
#include "scene.slang"

static const uint LAMP_NIGHT = 1;
static const uint LAMP_SPOT = 2;
static const uint LAMP_PANEL = 4;
static const uint LAMP_SHINING = 8;
static const uint NO_LAMP = 0xffffffff;
static const uint2 PROFILE_SIZE = uint2(32, 64);

bool lampsLit(Frame* frame) {
    return !QUIET && frame->lampNodeCount > 0;
}

uint nextLamp(Frame* frame, float3 position, inout uint node) {
    while (!QUIET && node < frame->lampNodeCount) {
        LampNode found = frame->lampNodes[node];
        bool inside = all(position >= found.low) && all(position <= found.high);
        node = inside ? node + 1 : found.next;
        if (inside && found.lamp != NO_LAMP) return found.lamp;
    }
    return NO_LAMP;
}

float lampPower(Frame* frame, Light light) {
    return (light.flags & LAMP_NIGHT) != 0 ? frame->night : 1.0;
}

float profileStrength(Frame* frame, uint profile, float3 away, float3 axis, float3 up) {
    float down = acos(clamp(dot(away, axis), -1.0, 1.0)) / PI * float(PROFILE_SIZE.y - 1);
    float turn = frac(atan2(dot(away, cross(axis, up)), dot(away, up)) / (2.0 * PI)) * float(PROFILE_SIZE.x);
    uint2 low = uint2(uint(turn) % PROFILE_SIZE.x, min(uint(down), PROFILE_SIZE.y - 2));
    uint right = (low.x + 1) % PROFILE_SIZE.x;
    float* table = frame->lampProfiles + profile * PROFILE_SIZE.x * PROFILE_SIZE.y;
    float2 part = float2(frac(turn), down - float(low.y));
    float above = lerp(table[low.y * PROFILE_SIZE.x + low.x], table[low.y * PROFILE_SIZE.x + right], part.x);
    float below = lerp(table[(low.y + 1) * PROFILE_SIZE.x + low.x], table[(low.y + 1) * PROFILE_SIZE.x + right], part.x);
    return lerp(above, below, part.y);
}

float3 lampShine(Frame* frame, Light light, float3 away) {
    float3 color = light.color * lampPower(frame, light);
    if ((light.flags & LAMP_SPOT) != 0) {
        float3 axis = decodeVertexNormal(light.axis);
        float along = dot(away, axis);
        float share = saturate((along - light.shape.x) * light.shape.y);
        if (share <= 0.0) return float3(0.0);
        color *= share * share;
        if (light.cookie != NO_LAMP) {
            float3 up = decodeVertexNormal(light.up);
            float edge = max(light.shape.x, 0.05);
            float spread = edge / sqrt(max(1.0 - edge * edge, 1e-4));
            float2 uv = float2(dot(away, cross(axis, up)), -dot(away, up)) * (spread * 0.5 / max(along, 1e-3)) + 0.5;
            color *= sampleMap(frame->materials[light.cookie].albedo, uv, 1.0).rgb;
        }
    }
    if (light.profile != NO_LAMP) {
        color *= profileStrength(frame, light.profile, away, decodeVertexNormal(light.axis), decodeVertexNormal(light.up));
    }
    return color;
}

float lampWindow(Light light, float squared) {
    float ratio = squared / (light.radius * light.radius);
    float window = saturate(1.0 - ratio * ratio);
    return window * window;
}

float panelFactor(Light light, float3 position, float3 normal) {
    float3 axis = decodeVertexNormal(light.axis);
    if (dot(position - light.position, axis) <= 0.0) return 0.0;
    float3 up = decodeVertexNormal(light.up) * light.shape.y;
    float3 side = cross(axis, decodeVertexNormal(light.up)) * light.shape.x;
    float3 middle = light.position - position;
    float3 corners[4] = {
        normalize(middle - side - up), normalize(middle + side - up), normalize(middle + side + up), normalize(middle - side + up)
    };
    float3 flow = float3(0.0);
    for (uint i = 0; i < 4; i++) {
        float3 a = corners[i];
        float3 b = corners[(i + 1) & 3];
        float3 turned = cross(a, b);
        float sine = length(turned);
        if (sine > 1e-6) flow += turned * (atan2(sine, dot(a, b)) / sine);
    }
    flow /= 2.0 * PI;
    float size = length(flow);
    if (size < 1e-8) return 0.0;
    float facing = dot(flow, normal) / size;
    if (dot(flow, middle) < 0.0) facing = -facing;
    return max(size * (size + facing) / (size + 1.0), 0.0);
}

float3 lampIrradiance(Frame* frame, uint index, float3 position, float3 normal, bool foliage, out float3 direction, out float distance) {
    Light light = frame->lights[index];
    float3 toLight = light.position - position;
    float squared = max(dot(toLight, toLight), 0.05);
    distance = sqrt(squared);
    direction = toLight / distance;
    float window = lampWindow(light, squared);
    if (window <= 0.0) return float3(0.0);
    if ((light.flags & LAMP_PANEL) != 0) {
        float area = 4.0 * light.shape.x * light.shape.y;
        float factor = panelFactor(light, position, normal);
        if (foliage) factor = 0.35 * (factor + panelFactor(light, position, -normal)) + 0.65 * max(factor, panelFactor(light, position, -normal));
        return light.color * (lampPower(frame, light) * window * factor * PI / area);
    }
    float facing = dot(normal, direction);
    if ((light.flags & LAMP_SHINING) != 0) {
        float wide = light.shape.x / distance;
        facing = foliage ? 0.35 + 0.65 * abs(facing) : saturate((facing + wide) / (1.0 + wide));
        return light.color * (0.25 / PI * light.shape.y * window * facing / (squared + light.shape.x * light.shape.x));
    }
    facing = foliage ? 0.35 + 0.65 * abs(facing) : saturate(facing);
    if (facing <= 0.0) return float3(0.0);
    return lampShine(frame, light, -direction) * (facing * window / (squared + 0.3));
}

float3 shiningSample(Frame* frame, Light light, float3 position, float3 normal, bool foliage, inout Random random, out float3 direction, out float distance) {
    Emitter source = frame->shining[light.cookie];
    float pick = random.next();
    uint low = 0;
    uint high = source.count - 1;
    while (low < high) {
        uint middle = (low + high) / 2;
        if (source.shares[middle] < pick) low = middle + 1;
        else high = middle;
    }
    float share = source.shares[low] - (low > 0 ? source.shares[low - 1] : 0.0);
    Triangle triangle = Triangle(frame->geometries[source.geometry], low);
    AnimatedInstance placed = frame->animated[source.instance];
    float3x4 toWorld = float3x4(placed.rows[0], placed.rows[1], placed.rows[2]);
    float3 a = mul(toWorld, float4(triangle.a.position, 1.0));
    float3 b = mul(toWorld, float4(triangle.b.position, 1.0)) - a;
    float3 c = mul(toWorld, float4(triangle.c.position, 1.0)) - a;
    float2 u = random.next2();
    if (u.x + u.y > 1.0) u = 1.0 - u;
    float3 away = a + b * u.x + c * u.y - position;
    float squared = max(dot(away, away), 1e-4);
    distance = sqrt(squared);
    direction = away / distance;
    float facing = dot(normal, direction);
    facing = foliage ? 0.35 + 0.65 * abs(facing) : saturate(facing);
    float3 middle = light.position - position;
    float cast = abs(dot(cross(b, c), direction)) * 0.5;
    return light.color * (facing * cast * lampWindow(light, dot(middle, middle)) / (squared * max(share, 1e-7) * PI));
}

float3 lampSample(Frame* frame, uint index, float3 position, float3 origin, float3 normal, bool foliage, inout Random random, out float3 direction, out float distance) {
    Light light = frame->lights[index];
    if ((light.flags & LAMP_SHINING) != 0) {
        float3 found = shiningSample(frame, light, position, normal, foliage, random, direction, distance);
        distance = distance * 0.998 - 0.002 - length(origin - position);
        return found;
    }
    float3 found = lampIrradiance(frame, index, position, normal, foliage, direction, distance);
    if ((light.flags & LAMP_PANEL) != 0) {
        float2 u = random.next2() * 2.0 - 1.0;
        float3 up = decodeVertexNormal(light.up);
        float3 side = cross(decodeVertexNormal(light.axis), up);
        float3 away = light.position + side * (u.x * light.shape.x) + up * (u.y * light.shape.y) - position;
        distance = max(length(away), 1e-3);
        direction = away / distance;
    } else {
        direction = coneDirection(direction, light.bulb / distance, random.next2());
    }
    distance -= light.clearance + length(origin - position);
    return found;
}

float3 sampleLamps(Frame* frame, float3 position, float3 normal, bool foliage, float3 origin, inout Random random) {
    float total = 0.0;
    float chosenWeight = 0.0;
    uint chosen = NO_LAMP;
    float3 direction;
    float distance;
    uint node = 0;
    for (uint lamp = nextLamp(frame, position, node); lamp != NO_LAMP; lamp = nextLamp(frame, position, node)) {
        float weight = luminance(lampIrradiance(frame, lamp, position, normal, foliage, direction, distance));
        if (weight <= 0.0) continue;
        total += weight;
        if (random.next() * total < weight) {
            chosen = lamp;
            chosenWeight = weight;
        }
    }
    if (chosenWeight <= 1e-6) return float3(0.0);
    float3 value = lampSample(frame, chosen, position, origin, normal, foliage, random, direction, distance);
    return value * (traceVisibility(frame, origin, direction, max(distance, 0.0)) * total / chosenWeight);
}

float3 secondLamps(Frame* frame, Surface surface, float3 normal, float open, inout Random random) {
    float3 sum = float3(0.0);
    float total = 0.0;
    float chosenWeight = 0.0;
    uint chosen = NO_LAMP;
    float3 direction;
    float distance;
    uint node = 0;
    for (uint lamp = nextLamp(frame, surface.position, node); lamp != NO_LAMP; lamp = nextLamp(frame, surface.position, node)) {
        float3 value = lampIrradiance(frame, lamp, surface.position, normal, false, direction, distance);
        if ((frame->lights[lamp].flags & LAMP_NIGHT) != 0) {
            sum += value * open;
            continue;
        }
        float weight = luminance(value);
        if (weight <= 0.0) continue;
        total += weight;
        if (random.next() * total < weight) {
            chosen = lamp;
            chosenWeight = weight;
        }
    }
    if (chosenWeight > 1e-6) {
        float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
        float3 value = lampSample(frame, chosen, surface.position, origin, normal, false, random, direction, distance);
        sum += value * (traceVisibility(frame, origin, direction, max(distance, 0.0)) * total / chosenWeight);
    }
    return surface.albedo * sum;
}

#endif
