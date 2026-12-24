#include <metal_stdlib>
using namespace metal;

struct Corner {
    float4 position [[position]];
    float2 place;
};

vertex Corner cover(uint index [[vertex_id]]) {
    float2 place = float2((index << 1) & 2, index & 2);
    return {float4(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, 0.0, 1.0), place};
}

fragment float4 show(Corner corner [[stage_in]], texture2d<float> picture [[texture(0)]]) {
    constexpr sampler smooth(filter::linear);
    return float4(picture.sample(smooth, corner.place).rgb, 1.0);
}
