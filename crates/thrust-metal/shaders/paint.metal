#include <metal_stdlib>
using namespace metal;

struct Quad {
    float4 place;
    ushort4 source;
    ushort4 color;
};

struct PaintOut {
    float4 position [[position]];
    float2 letter;
    float2 kind [[flat]];
    float4 color [[flat]];
};

vertex PaintOut paint_vertex(uint vertexId [[vertex_id]], uint instance [[instance_id]], const device Quad* quads [[buffer(0)]],
                             constant float2& pixel [[buffer(1)]]) {
    Quad quad = quads[instance];
    float2 corner = float2(vertexId & 1, vertexId >> 1);
    float2 point = (quad.place.xy + corner * quad.place.zw) * pixel * 2.0 - 1.0;
    PaintOut out;
    out.position = float4(point.x, -point.y, 0.0, 1.0);
    out.letter = float2(quad.source.xy & ushort2(0x7fff)) + corner * float2(quad.source.zw);
    out.kind = float2(quad.source.xy >> 15);
    out.color = float4(quad.color) / 65535.0;
    return out;
}

fragment float4 paint_fragment(PaintOut in [[stage_in]], texture2d<float> letters [[texture(0)]],
                               texture2d<float> pictures [[texture(1)]]) {
    constexpr sampler exact(coord::pixel, filter::nearest);
    if (in.kind.x > 0.5) {
        constexpr sampler smooth(coord::pixel, filter::linear);
        float2 at = in.letter / 8.0;
        float4 art = pictures.sample(smooth, mix(at, floor(at) + 0.5, in.kind.y));
        return in.color * float4(art.rgb / max(art.a, 0.002), art.a);
    }
    return float4(in.color.rgb, in.color.a * letters.sample(exact, in.letter).r);
}
