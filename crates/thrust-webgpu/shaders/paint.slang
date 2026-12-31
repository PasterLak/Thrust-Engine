[[vk::binding(0, 0)]] ConstantBuffer<float4> screen;
[[vk::binding(1, 0)]] Texture2D<float4> letters;
[[vk::binding(2, 0)]] Texture2D<float4> pictures;
[[vk::binding(3, 0)]] SamplerState smoothly;

struct QuadIn {
    [[vk::location(0)]] float4 place;
    [[vk::location(1)]] uint4 source;
    [[vk::location(2)]] float4 color;
    int number : SV_VulkanVertexID;
};

struct PaintOut {
    float4 position : SV_Position;
    float2 letter;
    nointerpolation float2 kind;
    nointerpolation float4 color;
};

[shader("vertex")]
PaintOut paintVertex(QuadIn quad) {
    float2 corner = float2(float(quad.number & 1), float(quad.number >> 1));
    float2 point = (quad.place.xy + corner * quad.place.zw) * screen.xy * 2.0 - 1.0;
    PaintOut output;
    output.position = float4(point.x, -point.y, 0.0, 1.0);
    output.letter = float2(quad.source.xy & 0x7fff) + corner * float2(quad.source.zw);
    output.kind = float2(quad.source.xy >> 15);
    output.color = quad.color;
    return output;
}

[shader("fragment")]
float4 paintFragment(PaintOut input) : SV_Target {
    float letter = letters.Load(int3(int2(input.letter), 0)).r;
    float2 at = input.letter / 8.0;
    uint wide, high;
    pictures.GetDimensions(wide, high);
    float2 spot = lerp(at, floor(at) + 0.5, input.kind.y) / float2(float(wide), float(high));
    float4 art = pictures.SampleLevel(smoothly, spot, 0.0);
    if (input.kind.x > 0.5) return input.color * float4(art.rgb / max(art.a, 0.002), art.a);
    return float4(input.color.rgb, input.color.a * letter);
}
