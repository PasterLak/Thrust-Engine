#ifndef THRUST_HAIR
#define THRUST_HAIR
#include "layers.slang"
#include "lights.slang"

static const float HAIR_KIND = 45.0 / 255.0;
static const float HAIR_LAYER = 1.5;

bool isHair(float kind) {
    return has(FLAG_LAYERED, FLAG_LAYERED) && abs(kind - HAIR_KIND) < 0.004;
}

bool isHair(Layers layers) {
    return layers.brushed > HAIR_LAYER;
}

float packStrand(float3 normal, float3 along, float dither) {
    float3 t, b;
    basis(normal, t, b);
    float turn = frac(atan2(dot(along, b), dot(along, t)) / (2.0 * PI) + 1.0);
    return float(uint(turn * 256.0 + dither) & 255) / 255.0;
}

float3 unpackStrand(float3 normal, float packed) {
    float3 t, b;
    basis(normal, t, b);
    float turn = round(packed * 255.0) / 256.0 * 2.0 * PI;
    return t * cos(turn) + b * sin(turn);
}

float3 strandAt(Frame* frame, Hit hit, float3 normal) {
    Triangle triangle = Triangle(frame->geometries[hit.geometry], hit.primitive);
    float3 a = triangle.a.position;
    float3 b = triangle.b.position;
    float3 c = triangle.c.position;
    float3 far = float3(triangle.a.uv.x, triangle.b.uv.x, triangle.c.uv.x);
    float middle = (far.x + far.y + far.z) / 3.0;
    float3 along = mul(float3x3(hit.toWorld), a * (far.x - middle) + b * (far.y - middle) + c * (far.z - middle));
    float3 t, s;
    basis(normal, t, s);
    along -= normal * dot(normal, along);
    return dot(along, along) > 1e-18 ? normalize(along) : t;
}

float3 strandTone(Frame* frame, Hit hit) {
    GeometryRecord record = frame->geometries[hit.geometry];
    uint* corners = record.indices + hit.primitive * 3;
    float2 b = hit.barycentrics;
    float2 uv = record.vertices[corners[0]].uv * (1.0 - b.x - b.y) + record.vertices[corners[1]].uv * b.x + record.vertices[corners[2]].uv * b.y;
    return float3((0.78 + 0.4 * uv.y) * lerp(0.55, 1.0, sqrt(saturate(uv.x))));
}

float strandLobe(float3 along, float3 h, float power) {
    float s = dot(along, h);
    return pow(max(1.0 - s * s, 0.0), power * 0.5) * sqrt((power + 2.0) / (2.0 * PI)) * 0.4;
}

float3 hairShine(float3 along, float3 normal, float3 view, float3 light, float3 albedo, float roughness) {
    static const float MIRROR = 0.046;
    float toward = dot(normal, light);
    float3 h = normalize(view + light);
    float wrapped = saturate(toward * 0.72 + 0.28);
    float power = clamp(2.0 / pow(max(roughness, 0.1), 3.0), 2.0, 400.0);
    float grazing = MIRROR + (1.0 - MIRROR) * pow(1.0 - saturate(dot(view, h)), 5.0);
    float first = strandLobe(normalize(along - normal * 0.12), h, power);
    float second = strandLobe(normalize(along + normal * 0.2), h, power * 0.3);
    float3 inner = sqrt(max(albedo, 0.0));
    float behind = pow(saturate(-dot(view, light)), 6.0) * saturate(1.0 - abs(toward) * 0.6);
    return wrapped * (grazing * first * 2.0 + inner * (second * 0.09)) + inner * albedo * (behind * 0.9);
}

float3 hairLight(float3 along, float3 normal, float3 view, float3 light, float3 albedo, float roughness) {
    float wrapped = saturate(dot(normal, light) * 0.72 + 0.28);
    float lengthwise = dot(along, light);
    float round = sqrt(max(1.0 - lengthwise * lengthwise, 0.0));
    return albedo * (wrapped * (0.55 + 0.45 * round)) + hairShine(along, normal, view, light, albedo, roughness);
}

#endif
