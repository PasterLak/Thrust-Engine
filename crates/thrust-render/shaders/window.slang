#ifndef WINDOW_SLANG
#define WINDOW_SLANG

struct Pane {
    float2 uv;
    float width;
    float tall;
    float3 alongU;
    float3 alongV;
    float seed;
    float on;
    uint first;
    uint count;
    float3 warm;
    float3 power;
};

float pick(float seed, float salt) {
    return frac(seed * salt + salt * 0.137);
}

float3 choose(float value, float3 a, float3 b, float3 c, float3 d) {
    return value < 0.25 ? a : value < 0.5 ? b : value < 0.75 ? c : d;
}

Pane paneAt(Frame* frame, Hit hit) {
    GeometryRecord record = frame->geometries[hit.geometry];
    Material material = frame->materials[record.material];
    Triangle triangle = Triangle(record, hit.primitive);
    float3x3 rotation = float3x3(hit.toWorld);
    float3 edge1 = mul(rotation, triangle.b.position - triangle.a.position);
    float3 edge2 = mul(rotation, triangle.c.position - triangle.a.position);
    float2 uv1 = triangle.b.uv - triangle.a.uv;
    float2 uv2 = triangle.c.uv - triangle.a.uv;
    float inverse = 1.0 / (uv1.x * uv2.y - uv1.y * uv2.x);
    Pane pane;
    pane.alongU = (edge1 * uv2.y - edge2 * uv1.y) * inverse;
    pane.alongV = (edge2 * uv1.x - edge1 * uv2.x) * inverse;
    pane.uv = triangle.a.uv + uv1 * hit.barycentrics.x + uv2 * hit.barycentrics.y;
    pane.width = max(length(pane.alongU), 1e-4);
    pane.tall = max(length(pane.alongV), 1e-4);
    pane.first = material.base & 0xffff;
    pane.count = material.base >> 16;
    bool shared = pane.count == 1;
    float seed = hash21((shared ? float2(0.0) : floor(pane.uv.xx)) + rooted(hit.toWorld._m03_m23) * 0.37);
    pane.seed = seed;
    pane.warm = lerp(float3(1.0, 0.5, 0.19), float3(1.0, 0.72, 0.42), pick(seed, 97.1));
    pane.on = shared ? 0.8 : pick(seed, 101.3) > 0.34 ? lerp(0.55, 1.25, pick(seed, 103.7)) : 0.02;
    pane.power = pane.warm * (pane.on * material.emissive * 0.46 * frame->night);
    return pane;
}

void glimpseRoom(Frame* frame, inout Surface surface, Pane pane) {
    surface.albedo = float3(0.02);
    surface.roughness = 0.04;
    surface.emission = float3(0.3, 0.25, 0.2) * (pane.power * lerp(0.9, 0.5, frac(pane.uv.y)) + skyAmbient(frame, surface.normal) * 0.2);
}

#endif
