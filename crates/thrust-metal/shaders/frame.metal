#include <metal_stdlib>
using namespace metal;

constant bool SKINNED [[function_constant(0)]];
constant bool CUTOUT [[function_constant(1)]];
constant bool NORMAL_MAP [[function_constant(2)]];
constant int CASCADES [[function_constant(3)]];
constant int SHADOW_TAPS [[function_constant(4)]];
constant int LAMP_LAYERS [[function_constant(5)]];

constant uint FOLIAGE = 1u;
constant uint WINDOW = 4u;
constant uint LAMP = 8u;
constant uint GRASS = 16u;
constant uint TINTED = 32u;
constant uint TERRAIN = 256u;
constant uint NEEDLES = 2048u;
constant uint BLENDED = 16384u;
constant uint GLOW = 16777216u;
constant uint LEAFY = FOLIAGE | GRASS | NEEDLES;

constant float NEAR = 0.1;
constant float FAR = 6000.0;

constexpr sampler smoothly(filter::linear, mip_filter::linear, address::clamp_to_edge);
constexpr sampler compared(filter::linear, address::clamp_to_edge, compare_func::less_equal);

struct Frame {
    float4x4 viewProjection;
    float4x4 cascades[4];
    float4 ambient[4];
    float4 splits;
    float4 cascadeTexels;
    packed_float3 eye;
    float time;
    packed_float3 right;
    float tanX;
    packed_float3 up;
    float tanY;
    packed_float3 forward;
    float exposure;
    packed_float3 light;
    float night;
    packed_float3 lightColor;
    float cloudCover;
    packed_float3 sun;
    float snow;
    packed_float3 moon;
    float wetness;
    float2 windHeading;
    float wind;
    float mist;
    float2 size;
    float cellScale;
    float cellBias;
    float rain;
    float snowfall;
    float shadowTexel;
    float padding;
};

struct Surface {
    packed_float3 tint;
    float emissive;
    float roughness;
    float metal;
    float uvScale;
    float cutoff;
    uint flags;
    uint padding[3];
};

struct Lamps {
    float4 places[64];
    float4 colors[64];
};

struct Vertex {
    packed_float3 position;
    packed_short2 normal;
    packed_float2 uv;
};

struct Influence {
    ushort4 joints;
    ushort4 weights;
};

struct Actor {
    int4 morphs;
    uint firstVertex;
    uint influences;
    uint padding[2];
};

struct MeshOut {
    float4 position [[position, invariant]];
    float2 uv;
    float3 world;
    float3 normal;
    float2 origin [[flat]];
};

struct ShadowOut {
    float4 position [[position]];
    float2 uv;
};

struct ScreenOut {
    float4 position [[position]];
    float2 corner;
};

static float luminance(float3 color) {
    return dot(color, float3(0.2126, 0.7152, 0.0722));
}

static float ramp(float from, float to, float value) {
    float t = saturate((value - from) / (to - from));
    return t * t * (3.0 - 2.0 * t);
}

static float hash21(float2 p) {
    float3 q = fract(float3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

static float valueNoise(float2 p) {
    float2 cell = floor(p);
    float2 f = p - cell;
    f = f * f * (3.0 - 2.0 * f);
    float low = mix(hash21(cell), hash21(cell + float2(1.0, 0.0)), f.x);
    float high = mix(hash21(cell + float2(0.0, 1.0)), hash21(cell + float2(1.0)), f.x);
    return mix(low, high, f.y);
}

static float fbm(float2 p) {
    return valueNoise(p) * 0.57 + valueNoise(p * 2.03 + 17.0) * 0.29 + valueNoise(p * 4.01 + 5.0) * 0.14;
}

static float2 upward(constant Frame& frame, float4 position) {
    return float2(position.x, frame.size.y - position.y);
}
