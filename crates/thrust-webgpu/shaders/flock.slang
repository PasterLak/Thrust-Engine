#include "dialect.slang"
#include "kinds.glsl"
#include "maps.slang"
#include "noise.glsl"
#include "shafts.glsl"
#include "shade.glsl"
[[vk::binding(0, 1)]] ConstantBuffer<Kinds> swarm;
#include "speck.glsl"
#include "ember.glsl"

struct FlockIn {
    [[vk::location(0)]] float4 birth;
    [[vk::location(1)]] float4 thrown;
    [[vk::location(2)]] float4 lit;
    [[vk::location(3)]] float4 sort;
    int number : SV_VulkanVertexID;
};

struct FlockOut {
    float4 position : SV_Position;
    float2 corner;
    float3 glowing;
    float3 lighted;
    float opacity;
    nointerpolation int form;
};

Speck thrownSpeck(FlockIn input) {
    Speck speck;
    speck.birth = input.birth;
    speck.thrown = input.thrown;
    speck.lit = input.lit;
    speck.sort = input.sort;
    return speck;
}

FlockOut shownSpot(Spot spot, vec4 position) {
    FlockOut output;
    output.position = spot.shown ? position : vec4(2.0, 2.0, 2.0, 1.0);
    output.corner = spot.corner;
    output.glowing = spot.glowing;
    output.lighted = spot.lighted;
    output.opacity = spot.opacity;
    output.form = spot.form;
    return output;
}

[shader("vertex")]
FlockOut speckVertex(FlockIn input) {
    Spot spot = speckSpot(thrownSpeck(input), input.number, false);
    return shownSpot(spot, seen(spot.world));
}

[shader("vertex")]
FlockOut trailVertex(FlockIn input) {
    Spot spot = trailSpot(thrownSpeck(input), input.number);
    return shownSpot(spot, seen(spot.world));
}

[shader("vertex")]
FlockOut speckShadowVertex(FlockIn input) {
    Spot spot = speckSpot(thrownSpeck(input), input.number, true);
    return shownSpot(spot, shadowed(spot.world));
}

[shader("fragment")]
float4 speckFragment(FlockOut input) : SV_Target {
    pixel = input.position.xy;
    return shadeSpeck(input.corner, input.glowing, input.lighted, input.opacity, input.form);
}

[shader("fragment")]
void speckShadowFragment(FlockOut input) {
    pixel = input.position.xy;
    castSpeck(input.corner, input.opacity, input.form);
}
