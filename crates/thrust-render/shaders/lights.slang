#ifndef THRUST_LIGHTS
#define THRUST_LIGHTS
#include "scene.slang"
#include "lamp_shine.slang"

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

float3 lampIrradiance(Frame* frame, uint index, float3 position, float3 normal, bool foliage, out float3 direction, out float distance, bool textured = true) {
    float3 toLight = frame->lights[index].position - position;
    float squared = max(dot(toLight, toLight), 0.05);
    distance = sqrt(squared);
    direction = toLight / distance;
    if (INTERIOR && !foliage && dot(normal, direction) <= 0.0) return float3(0.0);
    Light light = frame->lights[index];
    float window = lampWindow(light, squared);
    if (window <= 0.0) return float3(0.0);
    if (lampIs(light, LAMP_PANEL)) {
        float area = 4.0 * light.shape.x * light.shape.y;
        float factor = panelFactor(light, position, normal);
        if (foliage) factor = 0.35 * (factor + panelFactor(light, position, -normal)) + 0.65 * max(factor, panelFactor(light, position, -normal));
        return light.color * (lampPower(frame, light) * window * factor * PI / area);
    }
    float facing = dot(normal, direction);
    if (lampIs(light, LAMP_SHINING)) {
        float wide = light.shape.x / distance;
        facing = foliage ? 0.35 + 0.65 * abs(facing) : saturate((facing + wide) / (1.0 + wide));
        return light.color * (0.25 / PI * light.shape.y * window * facing / (squared + light.shape.x * light.shape.x));
    }
    facing = !foliage ? saturate(facing) : INTERIOR ? max(facing, -0.4 * facing) : 0.35 + 0.65 * abs(facing);
    if (facing <= 0.0) return float3(0.0);
    return lampShine(frame, light, -direction, textured) * (facing * window / (squared + 0.3));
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
    if (lampIs(light, LAMP_SHINING)) {
        float3 found = shiningSample(frame, light, position, normal, foliage, random, direction, distance);
        distance = distance * 0.998 - 0.002 - length(origin - position);
        return found;
    }
    float3 found = lampIrradiance(frame, index, position, normal, foliage, direction, distance);
    if (lampIs(light, LAMP_PANEL)) {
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

float3 limitedLamps(float3 lamps, float limit) {
    static const float ROOM = 8.0;
    if (any(isnan(lamps)) || any(isinf(lamps))) return float3(0.0);
    return lamps * min(1.0, limit * ROOM / max(luminance(lamps), 1e-6));
}

#ifdef FINE_PATHS
static const bool TRACES_PATHS = true;
#else
static const bool TRACES_PATHS = false;
#endif
static const uint LAMPS_WALKED = 32;
static const uint LAMP_DRAWS = 8;

struct LampAsk {
    float3 position;
    float3 normal;
    bool foliage;
    bool textured;
    bool beamless;
    bool nightApart;

    __init(float3 position, float3 normal, bool foliage) {
        this.position = position;
        this.normal = normal;
        this.foliage = foliage;
        this.textured = true;
        this.beamless = false;
        this.nightApart = false;
    }
};

struct LampChoice {
    uint lamp;
    float weight;
    float total;
    float3 night;

    __init() {
        lamp = NO_LAMP;
        weight = 0.0;
        total = 0.0;
        night = float3(0.0);
    }

    bool found() {
        return weight > 1e-6;
    }

    float scale() {
        return total / weight;
    }

    [mutating]
    void offer(Frame* frame, LampAsk ask, uint index, float share, inout Random random) {
        if (ask.beamless && isBeam(frame, index)) return;
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, index, ask.position, ask.normal, ask.foliage, direction, distance, ask.textured);
        if (ask.nightApart && (frame->lights[index].flags & LAMP_NIGHT) != 0) {
            night += value * share;
            return;
        }
        float bright = luminance(value);
        if (bright <= 0.0) return;
        total += bright * share;
        if (random.next() * total < bright * share) {
            lamp = index;
            weight = bright;
        }
    }
};

float lampPull(Frame* frame, LampAsk ask, uint node) {
    LampNode box = frame->lampNodes[node];
    if (any(ask.position < box.low) || any(ask.position > box.high)) return 0.0;
    LampPull pull = frame->lampPulls[node];
    float power = asfloat(pull.packed & 0xffff0000);
    float spread = asfloat(pull.packed << 16);
    float3 away = pull.center - ask.position;
    float below = !ask.foliage && dot(away, ask.normal) < -spread ? 0.02 : 1.0;
    return power * below / (max(dot(away, away), spread * spread) + 0.3);
}

uint drawLamp(Frame* frame, LampAsk ask, float pick, out float chance) {
    chance = 1.0;
    uint node = 0;
    while (frame->lampNodes[node].lamp == NO_LAMP) {
        uint left = node + 1;
        uint right = frame->lampNodes[left].next;
        float first = lampPull(frame, ask, left);
        float both = first + lampPull(frame, ask, right);
        if (!(both > 0.0)) return NO_LAMP;
        float share = first / both;
        bool turns = pick >= share;
        node = turns ? right : left;
        pick = min(turns ? (pick - share) / (1.0 - share) : pick / share, 0.99999994);
        chance *= turns ? 1.0 - share : share;
    }
    return frame->lampNodes[node].lamp;
}

LampChoice drawLamps(Frame* frame, LampAsk ask, uint draws, inout Random random) {
    LampChoice choice = LampChoice();
    for (uint i = 0; i < draws; i++) {
        float chance;
        uint lamp = drawLamp(frame, ask, (float(i) + random.next()) / float(draws), chance);
        if (lamp != NO_LAMP) choice.offer(frame, ask, lamp, 1.0 / (chance * float(draws)), random);
    }
    return choice;
}

LampChoice everyLamp(Frame* frame, LampAsk ask, uint most, out bool ended, inout Random random) {
    LampChoice choice = LampChoice();
    uint node = 0;
    uint count = 0;
    ended = true;
    for (uint lamp = nextLamp(frame, ask.position, node); lamp != NO_LAMP; lamp = nextLamp(frame, ask.position, node)) {
        if (count == most) {
            ended = false;
            break;
        }
        count++;
        choice.offer(frame, ask, lamp, 1.0, random);
    }
    return choice;
}

LampChoice chooseLamp(Frame* frame, LampAsk ask, inout Random random) {
    bool ended;
    if (TRACES_PATHS) return everyLamp(frame, ask, 0xffffffff, ended, random);
    LampChoice choice = everyLamp(frame, ask, LAMPS_WALKED, ended, random);
    if (ended) return choice;
    return drawLamps(frame, ask, LAMP_DRAWS, random);
}

float3 sampleLamps(Frame* frame, float3 position, float3 normal, bool foliage, float3 origin, inout Random random, bool beamless = false) {
    LampAsk ask = LampAsk(position, normal, foliage);
    ask.textured = !INTERIOR;
    ask.beamless = beamless;
    LampChoice choice = chooseLamp(frame, ask, random);
    if (!choice.found()) return float3(0.0);
    float3 direction;
    float distance;
    float3 value = lampSample(frame, choice.lamp, position, origin, normal, foliage, random, direction, distance);
    if (INTERIOR && foliage) origin = throughCloth(position, direction);
    return value * (traceVisibility(frame, origin, direction, max(distance, 0.0)) * particleShade(frame, origin, direction, max(distance, 0.0)) * choice.scale());
}

float3 secondLamps(Frame* frame, Surface surface, float3 normal, float open, inout Random random) {
    LampAsk ask = LampAsk(surface.position, normal, false);
    ask.nightApart = true;
    LampChoice choice = chooseLamp(frame, ask, random);
    float3 sum = choice.night * open;
    if (choice.found()) {
        float3 direction;
        float distance;
        float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
        float3 value = lampSample(frame, choice.lamp, surface.position, origin, normal, false, random, direction, distance);
        sum += value * (traceVisibility(frame, origin, direction, max(distance, 0.0)) * particleShade(frame, origin, direction, max(distance, 0.0)) * choice.scale());
    }
    return surface.albedo * sum;
}

#endif
