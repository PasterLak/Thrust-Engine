#include "dialect.slang"
#include "noise.glsl"
[[vk::binding(0, 2)]] Texture2D<float4> instances;
[[vk::binding(1, 2)]] Texture2D<float4> bones;
[[vk::binding(2, 2)]] Texture2D<float4> morphs;

vec4 instanceTexel(ivec2 spot) { return instances.Load(int3(spot, 0)); }
vec4 boneTexel(int texel) { return bones.Load(int3(texel & 1023, texel >> 10, 0)); }
vec4 morphTexel(int texel) { return morphs.Load(int3(texel & 1023, texel >> 10, 0)); }

#include "place.glsl"
#include "carried.slang"

struct MeshIn {
    [[vk::location(0)]] float3 position;
    [[vk::location(1)]] float2 normal;
    [[vk::location(2)]] float2 uv;
    [[vk::location(3)]] uint instance;
#ifdef BONES
    [[vk::location(4)]] uint4 joints;
    [[vk::location(5)]] float4 weights;
#endif
    int number : SV_VulkanVertexID;
    uint order : SV_VulkanInstanceID;
};

uint chosen(MeshIn input) {
    return PAINTED ? input.order : input.instance;
}

Placed placed(MeshIn input) {
    Shape shape;
    shape.place = input.position;
    shape.facing = decodeNormal(input.normal);
    Joints bent;
#ifdef BONES
    bent.bones = ivec4(input.joints);
    bent.weights = input.weights;
#else
    bent.bones = ivec4(0);
    bent.weights = vec4(0.0);
#endif
    bent.morphs = call.morphs;
    bent.number = input.number;
    return placeVertex(chosen(input), shape, bent);
}

[shader("vertex")]
MeshOut meshVertex(MeshIn input) {
    Placed spot = placed(input);
    MeshOut output;
    output.position = seen(spot.world);
    output.uv = input.uv;
    output.world = VEIL ? spot.eye : spot.world;
    output.normal = VEIL ? spot.local : spot.normal;
    output.origin = spot.origin;
    output.still = chosen(input) >> 31u == 0u ? 1.0 : 0.0;
    return output;
}

[shader("vertex")]
DepthOut earlyVertex(MeshIn input) {
    DepthOut output;
    output.position = seen(placed(input).world);
    output.uv = input.uv;
    return output;
}

[shader("vertex")]
DepthOut shadowVertex(MeshIn input) {
    DepthOut output;
    output.position = shadowed(placed(input).world);
    output.uv = input.uv;
    return output;
}
