#include <metal_stdlib>
using namespace metal;

using vec2 = float2;
using vec3 = float3;
using vec4 = float4;
using ivec2 = int2;
using ivec3 = int3;
using ivec4 = int4;
using uvec3 = uint3;
using uvec4 = uint4;
using mat3 = float3x3;
using mat4 = float4x4;

#define GLOBES
#define BLOCK(name) struct name
#define NAMED(name)
#define PACKED packed_float3
#define HELD
#define discard discard_fragment()
#define dFdx dfdx
#define dFdy dfdy
#define inversesqrt rsqrt
#define floatBitsToUint as_type<uint>

static float atan(float y, float x) {
    return atan2(y, x);
}

static float uintBitsToFloat(uint bits) {
    return as_type<float>(bits);
}

static float3 uintBitsToFloat(uint3 bits) {
    return as_type<float3>(bits);
}

template <typename Value, typename Span>
static Value mod(Value value, Span span) {
    return value - span * floor(value / span);
}

template <typename Value>
static Value radians(Value degree) {
    return degree * 0.017453293;
}

template <typename Value>
static Value degrees(Value radian) {
    return radian * 57.29578;
}

constant bool SKINNED [[function_constant(0)]];
constant bool CUTOUT [[function_constant(1)]];
constant bool NORMAL_MAP [[function_constant(2)]];
constant int CASCADES [[function_constant(3)]];
constant int SHADOW_TAPS [[function_constant(4)]];
constant int LAMP_LAYERS [[function_constant(5)]];
constant bool LAYERED [[function_constant(6)]];
constant bool STUDIO [[function_constant(7)]];
constant bool VEIL [[function_constant(8)]];
constant bool SHELTER [[function_constant(9)]];
constant bool REFLECTIONS [[function_constant(10)]];
constant bool MIRRORS [[function_constant(11)]];
constant bool LAMP_SHADOWS [[function_constant(12)]];
constant bool PAINTED [[function_constant(13)]];

constant float NEAR = 0.1;
constant float FAR = 6000.0;

constexpr sampler smoothly(filter::linear, mip_filter::linear, address::clamp_to_edge);
constexpr sampler exactly(filter::nearest, address::clamp_to_edge);
constexpr sampler compared(filter::linear, address::clamp_to_edge, compare_func::less_equal);
