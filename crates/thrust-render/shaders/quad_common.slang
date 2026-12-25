struct Quad {
    float2 corner;
    float2 along;
    float2 down;
    uint2 source;
    uint2 clip;
    uint colors[2];
    uint border;
    uint style;
    float radius;
    float borderWidth;
};

struct QuadPush {
    Quad* quads;
    uint* sheet;
    uint2 size;
    uint2 sheetSize;
    uint atlas;
    float paperWhite;
};

[[vk::binding(0)]] Texture2D<float4> textures[];
[[vk::binding(2)]] SamplerState samplers[6];
[[vk::push_constant]] ConstantBuffer<QuadPush> push;

static const uint PLAIN = 0;
static const uint SHARP = 1;
static const uint SMOOTH = 2;
static const uint SHEET = 3;
static const uint TRIANGLE = 1 << 8;
static const uint GLOW = 1 << 9;

struct Point {
    float4 position: SV_Position;
    noperspective float2 place: PLACE;
    nointerpolation uint index: INDEX;
};

float4 unpackColor(uint color) {
    return float4((uint4(color) >> uint4(0, 8, 16, 24)) & 255) / 255.0;
}

uint4 unpackPairs(uint2 pairs) {
    return uint4(pairs.x & 0xffff, pairs.x >> 16, pairs.y & 0xffff, pairs.y >> 16);
}
