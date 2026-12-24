#ifndef THRUST_BRUSHED
#define THRUST_BRUSHED
#include "layers.slang"
#include "scene.slang"

float3 groovesAt(Frame* frame, Hit hit, float3 normal) {
    Triangle triangle = Triangle(frame->geometries[hit.geometry], hit.primitive);
    float2 uv1 = triangle.b.uv - triangle.a.uv;
    float2 uv2 = triangle.c.uv - triangle.a.uv;
    float3 edge1 = triangle.b.position - triangle.a.position;
    float3 edge2 = triangle.c.position - triangle.a.position;
    float side = uv1.x * uv2.y - uv1.y * uv2.x < 0.0 ? -1.0 : 1.0;
    float3 along = mul(float3x3(hit.toWorld), (edge1 * uv2.y - edge2 * uv1.y) * side);
    float3 t, b;
    basis(normal, t, b);
    along -= normal * dot(normal, along);
    return dot(along, along) > 1e-16 ? normalize(along) : t;
}

#endif
