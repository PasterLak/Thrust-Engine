#ifndef THRUST_REFLECTANCE
#define THRUST_REFLECTANCE
#include "fogging.slang"
#include "volumes.slang"

float3 environmentScale(float3 f0, float roughness, float facing) {
    float4 r = roughness * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a + r.zw;
    return f0 * ab.x + ab.y;
}

float3 keySpecular(float3 normal, float3 view, float3 light, float3 f0, float roughness) {
    float3 h = normalize(view + light);
    float nl = saturate(dot(normal, light));
    float nv = max(dot(normal, view), 1e-3);
    float nh = saturate(dot(normal, h));
    float a = max(roughness * roughness, 0.003);
    float a2 = a * a;
    float d = nh * nh * (a2 - 1.0) + 1.0;
    float distribution = a2 / max(d * d, 1e-9);
    float visibility = 0.25 / max(lerp(2.0 * nl * nv, nl + nv, a) * 0.5, 1e-3);
    float3 fresnel = f0 + (1.0 - f0) * pow(1.0 - saturate(dot(view, h)), 5.0);
    return min(distribution * visibility * nl, 60.0) * fresnel;
}

bool reconstructs(Frame* frame) {
    return (frame->features & USE_RECONSTRUCTION) != 0;
}

void writeGuides(Frame* frame, uint2 pixel, float3 diffuse, float3 specular, float3 normal, float roughness, float reach) {
    if (!reconstructs(frame)) return;
    images[frame->guideDiffuse][pixel] = float4(diffuse, 1.0);
    images[frame->guideSpecular][pixel] = float4(specular, 1.0);
    images[frame->guideNormals][pixel] = float4(normal, roughness);
    images[frame->guideDistance][pixel] = float4(reach);
}

float groundShare(float3 normal, float3 mirror, float roughness) {
    float spread = 0.05 + roughness * 0.6;
    return smoothstep(-spread, spread, -mirror.y) * saturate(2.0 - 2.0 * normal.y);
}

float3 groundLight(Frame* frame, float3 normal, float3 around) {
    float open = 0.5 + 0.5 * normal.y;
    float3 sky = skyRadiance(frame, normalize(float3(normal.x, max(normal.y, 0.0) + 0.6, normal.z)), 7.0);
    return max(around, (around - sky * open) / max(1.0 - open, 0.35));
}

float3 glossyNormal(float3 normal, float roughness, float2 u) {
    float a = roughness * roughness;
    float cosine = sqrt((1.0 - u.x) / (1.0 + (a * a - 1.0) * u.x));
    float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
    float turn = 2.0 * PI * u.y;
    float3 t, b;
    basis(normal, t, b);
    return normalize(t * (sine * cos(turn)) + b * (sine * sin(turn)) + normal * cosine);
}

static const float UNREACHED = 65504.0;

#endif
