#ifndef THRUST_EYE
#define THRUST_EYE
#include "layers.slang"
#include "lights.slang"
#include "skin_light.slang"

static const float EYE_KIND = 32.0 / 255.0;
static const float EYE_LAYER = 2.5;
static const float EYE_MIRROR = 0.025;
static const float DRAWN_PUPIL = 0.3;
static const float EYE_ROUGHNESS = 0.045;
static const float PANEL_GLARE = 2.2;

bool isEye(float kind) {
    return has(FLAG_LAYERED, FLAG_LAYERED) && abs(kind - EYE_KIND) < 0.004;
}

bool isEye(Material material) {
    return has(material.flags, FLAG_LAYERED) && material.brushed > EYE_LAYER;
}

float eyeLod(float cone, float width) {
    return log2(max(cone / width, 1e-7)) + 10.0;
}

float3 eyeRelief(Material material, float2 uv, float lod) {
    if (material.normal == NO_TEXTURE) return float3(0.0, 0.0, 1.0);
    float2 xy = sampleMap(material.normal, uv, lod).rg * 2.0 - 1.0;
    return float3(xy.x, -xy.y, sqrt(saturate(1.0 - dot(xy, xy))));
}

float applyEye(inout Surface surface, Material material, Hit hit, float3 direction, float cone) {
    float3x3 rotation = float3x3(hit.toWorld);
    float scale = length(rotation[0]);
    float3 local = hit.local;
    float3 normal = normalize(mul(surface.smooth, rotation));
    float3 view = normalize(mul(direction, rotation));
    if (dot(normal, view) > -0.02) normal = normalize(normal - view * (dot(normal, view) + 0.02));
    cone /= scale;
    float iris = material.verge;
    float radial = length(local.xy);
    float window = local.z > 0.0 ? 1.0 - smoothstep(iris * 0.84, iris * 1.12, radial) : 0.0;

    float2 whiteUv = float2(0.25 + local.x * material.uvScale * 0.24, 0.5 - local.y * material.uvScale * 0.48);
    float whiteLod = eyeLod(cone * material.uvScale * 0.24, 1.0);
    float3 white = local.z > 0.0 ? sampleMap(material.albedo, whiteUv, whiteLod).rgb : float3(0.6, 0.4, 0.35);
    white *= material.color;
    float3 relief = local.z > 0.0 ? eyeRelief(material, whiteUv, whiteLod) : float3(0.0, 0.0, 1.0);
    float3 clear = normalize(normal + float3(relief.xy * (0.35 * (1.0 - window)), 0.0));

    float3 color = white;
    float3 soft = normal;
    if (window > 0.0) {
        float3 inside = refract(view, normal, 1.0 / material.ior);
        float2 seen = local.xy + inside.xy * max((material.coat - local.z) / min(inside.z, -0.05), 0.0);
        float away = length(seen) / iris;
        float2 outward = seen / max(length(seen), 1e-6);
        float pupil = material.sheen;
        float drawn = away < pupil ? away / pupil * DRAWN_PUPIL : DRAWN_PUPIL + (away - pupil) / (1.0 - pupil) * (1.0 - DRAWN_PUPIL);
        float2 irisUv = float2(0.75, 0.5) + outward * min(drawn, 1.02) * float2(0.23, -0.46);
        float irisLod = eyeLod(cone * 0.23 / iris, 1.0);
        float3 fibers = sampleMap(material.albedo, irisUv, irisLod).rgb;
        float3 bumps = eyeRelief(material, irisUv, irisLod);
        fibers *= 1.0 - smoothstep(0.82, 1.06, away) * 0.75;
        fibers *= smoothstep(pupil * 0.88, pupil * 1.10, away);
        float3 bowl = normalize(float3(bumps.xy * 0.9 - outward * (0.55 * smoothstep(0.1, 0.8, away)), 1.0));
        color = lerp(white, fibers, window);
        soft = normalize(lerp(normal, bowl, window));
    }
    surface.albedo = saturate(color);
    surface.shading = normalize(mul(rotation, soft));
    surface.normal = normalize(mul(rotation, clear));
    surface.smooth = surface.normal;
    surface.roughness = lerp(max(material.roughness, EYE_ROUGHNESS), EYE_ROUGHNESS, window);
    surface.metal = 0.0;
    return material.scatter * scale * (1.0 - window);
}

float lidShade(Frame* frame, float3 position, float3 normal, float reach, float2 seed) {
    static const int RAYS = 8;
    float3 t, b;
    basis(normal, t, b);
    float covered = 0.0;
    for (int i = 0; i < RAYS; i++) {
        float turn = (float(i) + seed.x) / float(RAYS) * 2.0 * PI;
        float up = lerp(0.12, 0.75, frac(seed.y + float(i) * 0.618034));
        float3 direction = (t * cos(turn) + b * sin(turn)) * sqrt(1.0 - up * up) + normal * up;
        RayQuery<RAY_FLAG_FORCE_OPAQUE> query;
        RayDesc ray = {position + normal * (reach * 0.02), 0.0, direction, reach};
        query.TraceRayInline(scene, RAY_FLAG_NONE, MASK_CASTERS, ray);
        query.Proceed();
        if (query.CommittedStatus() == COMMITTED_TRIANGLE_HIT) covered += 1.0 - 0.7 * query.CommittedRayT() / reach;
    }
    return 1.0 - covered / float(RAYS) * 0.72;
}

float3 panelsSeen(Frame* frame, float3 position, float3 origin, float3 direction, float limit) {
    static const int MOST_PANELS = 12;
    float3 sum = float3(0.0);
    uint node = 0;
    uint lamp = nextLamp(frame, position, node);
    [loop]
    for (int i = 0; i < MOST_PANELS && lamp != NO_LAMP; i++) {
        Light light = frame->lights[lamp];
        lamp = nextLamp(frame, position, node);
        if ((light.flags & LAMP_PANEL) == 0) continue;
        float3 axis = decodeVertexNormal(light.axis);
        float toward = dot(direction, axis);
        if (toward > -1e-3) continue;
        float distance = dot(light.position - origin, axis) / toward;
        if (distance <= 0.0 || distance > limit) continue;
        float3 up = decodeVertexNormal(light.up);
        float3 struck = origin + direction * distance - light.position;
        float2 across = abs(float2(dot(struck, cross(axis, up)), dot(struck, up))) / light.shape.xy;
        float2 edge = 1.0 - smoothstep(0.93, 1.02, across);
        float3 away = light.position - position;
        float bright = 1.15 - 0.35 * dot(across, across) * 0.5;
        sum += light.color * (PANEL_GLARE * lampPower(frame, light) * lampWindow(light, dot(away, away)) * edge.x * edge.y * bright / (4.0 * light.shape.x * light.shape.y));
    }
    return sum;
}

#endif
