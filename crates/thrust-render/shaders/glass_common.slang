#ifndef THRUST_GLASS_COMMON
#define THRUST_GLASS_COMMON
#include "scene.slang"

static const float PANE_INDEX = 1.5;

struct Crossing {
    float3 position;
    float3 normal;
    float3 shading;
    float3 tint;
    float3 metal;
    float roughness;
    float eta;
    float film;
    bool thin;
};

bool isGlass(Frame* frame, Hit hit) {
    return hit.valid && has(FLAG_GLASS, FLAG_GLASS) && has(frame->materials[frame->geometries[hit.geometry].material].flags, FLAG_GLASS);
}

bool isMirror(Frame* frame, Hit hit) {
    if (!hit.valid) return false;
    Material material = frame->materials[frame->geometries[hit.geometry].material];
    return material.metal > 0.5 && material.roughness < 0.15 && material.arm == NO_TEXTURE;
}

Crossing crossingAt(Frame* frame, Hit hit, float3 origin, float3 direction) {
    GeometryRecord record = frame->geometries[hit.geometry];
    Material material = frame->materials[record.material];
    Triangle triangle = Triangle(record, hit.primitive);
    float3 weights = float3(1.0 - hit.barycentrics.x - hit.barycentrics.y, hit.barycentrics);
    float3x3 rotation = float3x3(hit.toWorld);
    float3 flat = cross(mul(rotation, triangle.b.position - triangle.a.position), mul(rotation, triangle.c.position - triangle.a.position));
    flat = normalize(flat);
    float3 smooth = mul(rotation, decodeVertexNormal(triangle.a.normal) * weights.x + decodeVertexNormal(triangle.b.normal) * weights.y +
                                  decodeVertexNormal(triangle.c.normal) * weights.z);
    smooth = dot(smooth, smooth) > 1e-12 ? normalize(smooth) : flat;
    if (dot(flat, smooth) < 0.0) flat = -flat;
    bool entering = dot(flat, direction) < 0.0;
    Crossing crossing;
    crossing.thin = material.ior <= 1.001;
    crossing.position = origin + direction * hit.distance;
    crossing.normal = entering ? flat : -flat;
    crossing.shading = entering ? smooth : -smooth;
    if (dot(crossing.shading, direction) > -0.01) crossing.shading = crossing.normal;
    crossing.eta = crossing.thin ? 1.0 / PANE_INDEX : entering ? 1.0 / material.ior : material.ior;
    crossing.roughness = material.roughness;
    crossing.film = crossing.thin ? material.coat * 0.3 : 0.0;
    float3 color = material.color;
    if (material.albedo != NO_TEXTURE) {
        float2 uv = triangle.a.uv * weights.x + triangle.b.uv * weights.y + triangle.c.uv * weights.z;
        color *= sampleMap(material.albedo, uv * material.uvScale, 1.0).rgb;
    }
    crossing.metal = color;
    crossing.tint = crossing.thin ? color : sqrt(max(color, 0.0));
    return crossing;
}

float3 glassFacet(Crossing crossing, float3 direction, float2 u) {
    if (crossing.roughness < 0.03) return crossing.shading;
    float a = crossing.roughness * crossing.roughness;
    float cosine = sqrt((1.0 - u.x) / (1.0 + (a * a - 1.0) * u.x));
    float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
    float3 t, b;
    basis(crossing.shading, t, b);
    float3 facet = normalize(t * (sine * cos(2.0 * PI * u.y)) + b * (sine * sin(2.0 * PI * u.y)) + crossing.shading * cosine);
    return dot(facet, direction) < -0.01 ? facet : crossing.shading;
}

float glassMirror(Crossing crossing, float3 direction, float3 facet) {
    float c = saturate(-dot(direction, facet));
    float squared = crossing.eta * crossing.eta * (1.0 - c * c);
    if (squared >= 1.0) return 1.0;
    float t = sqrt(1.0 - squared);
    float across = (crossing.eta * c - t) / (crossing.eta * c + t);
    float along = (crossing.eta * t - c) / (crossing.eta * t + c);
    float share = 0.5 * (across * across + along * along);
    return crossing.thin ? lerp(2.0 * share / (1.0 + share), 1.0, crossing.film) : share;
}

float3 mirrorAt(Crossing crossing, float3 direction, float3 facet, out float3 origin) {
    float3 turned = reflect(direction, facet);
    float below = dot(turned, crossing.normal);
    if (below < 0.01) turned = normalize(turned + crossing.normal * (0.01 - below));
    origin = offsetOrigin(crossing.position, crossing.normal, 1.0);
    return turned;
}

float3 passAt(Crossing crossing, float3 direction, float3 facet, out float3 origin) {
    float3 turned = direction;
    if (!crossing.thin) {
        turned = refract(direction, facet, crossing.eta);
    } else if (crossing.roughness >= 0.03) {
        turned = normalize(direction + (crossing.shading - facet) * 0.5);
    }
    float above = dot(turned, crossing.normal);
    if (above > -0.01) turned = normalize(turned - crossing.normal * (above + 0.01));
    origin = offsetOrigin(crossing.position, -crossing.normal, 1.0);
    return turned;
}

Hit traceClear(Frame* frame, inout float3 origin, float3 direction, float limit, uint mask, float spread, inout float3 kept, out float travelled) {
    static const int MOST_PANES = 6;
    travelled = 0.0;
    Hit hit;
    for (int i = 0; i < MOST_PANES; i++) {
        hit = traceClosest(frame, origin, direction, limit, mask, spread);
        if (!isGlass(frame, hit)) break;
        Crossing crossing = crossingAt(frame, hit, origin, direction);
        kept *= crossing.tint * (1.0 - min(glassMirror(crossing, direction, crossing.shading), 0.3));
        origin = offsetOrigin(crossing.position, -crossing.normal, 1.0);
        travelled += hit.distance;
    }
    return hit;
}

#endif
