#ifndef THRUST_SKIN_LIGHT
#define THRUST_SKIN_LIGHT
#include "lights.slang"

static const float3 SKIN_SPREAD = float3(1.0, 0.4, 0.22);
static const float SKIN_MIRROR = 0.028;
static const float SCATTER_LIMIT = 0.02;
static const int SCATTER_TAPS = 16;
static const int SCATTER_STEPS = 192;

bool isSkin(float kind) {
    return has(FLAG_SKIN, FLAG_SKIN) && abs(kind - SKIN_KIND) < 0.01;
}

float packScatter(float scatter) {
    return sqrt(saturate(scatter / SCATTER_LIMIT));
}

float3 scatterSpan(float packed) {
    return max(SKIN_SPREAD * (packed * packed * SCATTER_LIMIT), 1e-6);
}

float3 scatterAt(float distance, float3 span) {
    float3 near = exp(-distance / (3.0 * span));
    return near * (1.0 + near * near) / (span * max(distance, 1e-6));
}

float scatterRadius(float u, float span) {
    float rest = max(1.0 - u, 1e-4);
    float g = 1.0 + 4.0 * rest * (2.0 * rest + sqrt(1.0 + 4.0 * rest * rest));
    float n = pow(g, -1.0 / 3.0);
    float c = 1.0 + g * n * n + n;
    return 3.0 * log(c / (4.0 * rest)) * span;
}

float2 pixelAt(Frame* frame, float3 position) {
    float3 away = position - frame->eye;
    float3 flat = frame->parallel != 0 ? away : away * (dot(frame->axis, frame->forward) / max(dot(away, frame->forward), 1e-4)) - frame->axis;
    float2 ndc = float2(dot(flat, frame->right) / frame->tanX, dot(flat, frame->up) / frame->tanY);
    return float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * float2(frame->size) - 0.5 - frame->jitter;
}

float3 arriving(Frame* frame, uint lit, uint2 pixel, float3 shading) {
    float4 light = images[lit][pixel];
    return frame->lightColor * (saturate(dot(shading, frame->lightDirection)) * light.a) + light.rgb;
}

float3 scatteredLight(Frame* frame, uint lit, uint2 pixel, float3 position, float3 normal, float distance, float packed, float kind, float3 own, inout Random random) {
    float3 span = scatterSpan(packed);
    float pixels = span.r * float(frame->size.y) / (2.0 * frame->tanY * (frame->parallel != 0 ? 1.0 : distance));
    if (pixels < 0.2) return own;
    float3 t, b;
    basis(normal, t, b);
    float turn = random.next() * 2.0 * PI;
    float start = random.next();
    float3 sum = float3(0.0);
    float3 weights = float3(0.0);
    [loop]
    for (int i = 0; i < SCATTER_TAPS; i++) {
        float radius = scatterRadius((float(i) + start) / float(SCATTER_TAPS), span.r);
        float angle = turn + float(i) * 2.39996;
        float3 aside = position + (t * cos(angle) + b * sin(angle)) * radius;
        int2 tap = int2(round(pixelAt(frame, aside)));
        if (any(tap < 0) || any(tap >= int2(frame->size))) continue;
        if (abs(images[frame->material][tap].z - kind) > 0.01) continue;
        float3 place = worldPosition(frame, uint2(tap), images[frame->depth][tap].r);
        float3 shading = decodeOct(images[frame->normals][tap].xy);
        float3 weight = scatterAt(max(length(place - position), radius), span) / scatterAt(radius, span).r;
        sum += arriving(frame, lit, uint2(tap), shading) * weight;
        weights += weight;
    }
    float3 floor = float3(0.02 * float(SCATTER_TAPS));
    return (sum + own * floor) / (weights + floor);
}

float3 passedShare(float thick, float3 span) {
    return 0.25 * exp(-thick / span) + 0.75 * exp(-thick / (3.0 * span));
}

float skinDepth(Frame* frame, float3 position, float3 normal, float3 direction, float limit) {
    static const float INSIDE = 0.0004;
    Hit hit = traceClosest(frame, position - normal * INSIDE, direction, limit, MASK_CASTERS, 0.0);
    return hit.valid ? hit.distance : -1.0;
}

float skinLobe(float3 normal, float3 view, float3 light, float roughness) {
    float3 h = normalize(view + light);
    float nl = saturate(dot(normal, light));
    float nv = max(dot(normal, view), 1e-3);
    float nh = saturate(dot(normal, h));
    float a = max(roughness * roughness, 0.003);
    float d = nh * nh * (a * a - 1.0) + 1.0;
    float visibility = 0.25 / max(lerp(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3);
    float fresnel = SKIN_MIRROR + (1.0 - SKIN_MIRROR) * pow(1.0 - saturate(dot(view, h)), 5.0);
    return min(a * a / max(d * d, 1e-9) * visibility * nl, 60.0) * fresnel;
}

float skinGloss(float3 normal, float3 view, float3 light, float roughness) {
    return skinLobe(normal, view, light, roughness) * 0.88 + skinLobe(normal, view, light, roughness * 0.7) * 0.12;
}

float glossWidth(Light light, float roughness, float distance) {
    if ((light.flags & LAMP_PANEL) == 0) return roughness;
    float a = roughness * roughness + 0.3 * max(light.shape.x, light.shape.y) / distance;
    return sqrt(min(a, 1.0));
}

float3 lampGloss(Frame* frame, float3 position, float3 normal, float3 view, float roughness, float3 arrived) {
    static const int MOST_LAMPS = 8;
    float3 gloss = float3(0.0);
    float3 open = float3(0.0);
    float3 direction;
    float distance;
    uint node = 0;
    uint lamp = nextLamp(frame, position, node);
    [loop]
    for (int i = 0; i < MOST_LAMPS && lamp != NO_LAMP; i++) {
        float3 reached = lampIrradiance(frame, lamp, position, normal, false, direction, distance);
        float facing = dot(normal, direction);
        if (facing > 0.0) {
            open += reached;
            gloss += reached * (skinGloss(normal, view, direction, glossWidth(frame->lights[lamp], roughness, distance)) / max(facing, 0.05));
        }
        lamp = nextLamp(frame, position, node);
    }
    return gloss * saturate(luminance(arrived) / max(luminance(open), 1e-6));
}

float3 seenGloss(Frame* frame, Surface surface, float3 view, inout Random random) {
    float3 direction;
    float distance;
    float total = 0.0;
    float chosenWeight = 0.0;
    uint chosen = NO_LAMP;
    uint node = 0;
    for (uint lamp = nextLamp(frame, surface.position, node); lamp != NO_LAMP; lamp = nextLamp(frame, surface.position, node)) {
        float weight = luminance(lampIrradiance(frame, lamp, surface.position, surface.shading, false, direction, distance));
        if (weight <= 0.0) continue;
        total += weight;
        if (random.next() * total < weight) {
            chosen = lamp;
            chosenWeight = weight;
        }
    }
    if (chosenWeight <= 1e-6) return float3(0.0);
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    float3 value = lampSample(frame, chosen, surface.position, origin, surface.shading, false, random, direction, distance);
    float3 middle = frame->lights[chosen].position - surface.position;
    float gloss = skinGloss(surface.shading, view, normalize(middle), glossWidth(frame->lights[chosen], surface.roughness, length(middle))) / max(dot(surface.shading, direction), 0.05);
    return value * (gloss * traceVisibility(frame, origin, direction, max(distance, 0.0)) * total / chosenWeight);
}

void leaveSkin(Frame* frame, Hit hit, float3 position, float3 direction, inout Surface surface) {
    Triangle triangle = Triangle(frame->geometries[hit.geometry], hit.primitive);
    float3x3 rotation = float3x3(hit.toWorld);
    float3 normal = cross(mul(rotation, triangle.b.position - triangle.a.position), mul(rotation, triangle.c.position - triangle.a.position));
    normal = normalize(dot(normal, direction) < 0.0 ? -normal : normal);
    float2 b = hit.barycentrics;
    float3 smooth = decodeVertexNormal(triangle.a.normal) * (1.0 - b.x - b.y) + decodeVertexNormal(triangle.b.normal) * b.x + decodeVertexNormal(triangle.c.normal) * b.y;
    smooth = normalize(mul(rotation, smooth));
    surface.position = position + direction * hit.distance;
    surface.normal = normal;
    surface.shading = dot(smooth, normal) < 0.0 ? -smooth : smooth;
    surface.albedo = float3(1.0);
    surface.metal = 0.0;
    surface.roughness = 1.0;
}

bool skinWalk(Frame* frame, inout Surface surface, float scatter, inout Random random, out float3 kept) {
    float3 color = clamp(surface.albedo, 0.001, 0.98);
    float3 single = 1.0 - exp(color * (-5.09406 + color * (2.61188 - color * 4.31805)));
    float3 thick = 1.0 / (max(scatter * SKIN_SPREAD, 1e-6) * (1.9 - color + 3.5 * (color - 0.8) * (color - 0.8)));
    float3 position = surface.position - surface.normal * 2e-5;
    float3 direction = cosineDirection(-surface.normal, random.next2());
    kept = float3(1.0);
    [loop]
    for (int i = 0; i < SCATTER_STEPS; i++) {
        float3 share = kept / max(kept.r + kept.g + kept.b, 1e-6);
        float pick = random.next();
        float chosen = pick < share.r ? thick.r : pick < share.r + share.g ? thick.g : thick.b;
        float free = -log(max(1.0 - random.next(), 1e-7)) / chosen;
        Hit hit = traceClosest(frame, position, direction, free, MASK_ALL & ~4u, 0.0);
        float3 left = exp(-thick * (hit.valid ? hit.distance : free));
        if (hit.valid) {
            kept *= left / max(dot(share, left), 1e-9);
            leaveSkin(frame, hit, position, direction, surface);
            return true;
        }
        kept *= left * thick * single / max(dot(share, left * thick), 1e-9);
        position += direction * free;
        float2 u = random.next2();
        float height = 1.0 - 2.0 * u.x;
        float wide = sqrt(max(1.0 - height * height, 0.0));
        direction = float3(wide * cos(2.0 * PI * u.y), height, wide * sin(2.0 * PI * u.y));
    }
    return false;
}

#endif
