typealias vec2 = float2;
typealias vec3 = float3;
typealias vec4 = float4;
typealias ivec2 = int2;
typealias ivec3 = int3;
typealias uvec2 = uint2;
typealias uvec3 = uint3;

float mix(float a, float b, float t) { return lerp(a, b, t); }
float2 mix(float2 a, float2 b, float t) { return lerp(a, b, t); }
float3 mix(float3 a, float3 b, float t) { return lerp(a, b, t); }
float4 mix(float4 a, float4 b, float t) { return lerp(a, b, t); }
float2 mix(float2 a, float2 b, float2 t) { return lerp(a, b, t); }
float3 mix(float3 a, float3 b, float3 t) { return lerp(a, b, t); }
float4 mix(float4 a, float4 b, float4 t) { return lerp(a, b, t); }

float fract(float x) { return x - floor(x); }
float2 fract(float2 x) { return x - floor(x); }
float3 fract(float3 x) { return x - floor(x); }
float4 fract(float4 x) { return x - floor(x); }

float mod(float x, float y) { return x - y * floor(x / y); }
float2 mod(float2 x, float y) { return x - y * floor(x / y); }
float3 mod(float3 x, float y) { return x - y * floor(x / y); }
float2 mod(float2 x, float2 y) { return x - y * floor(x / y); }
float3 mod(float3 x, float3 y) { return x - y * floor(x / y); }

float inversesqrt(float x) { return rsqrt(x); }
float atan(float x) { return ::atan(x); }
float atan(float y, float x) { return atan2(y, x); }
float ramp(float from, float to, float value) { return smoothstep(from, to, value); }
float fbm(float2 p) { return valueNoise(p) * 0.57 + valueNoise(p * 2.03 + 17.0) * 0.29 + valueNoise(p * 4.01 + 5.0) * 0.14; }
