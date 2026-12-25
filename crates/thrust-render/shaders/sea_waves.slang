#include "sampling.slang"
#include "sea_common.slang"

struct Wave {
    float height;
    float2 slope;
    float2 shift;
    float3 squeeze;
};

Wave waveAt(Frame* frame, float2 texel, uint layer) {
    int2 base = int2(floor(texel));
    float2 f = texel - float2(base);
    float4 a = float4(0.0);
    float4 b = float4(0.0);
    for (int i = 0; i < 4; i++) {
        int2 offset = int2(i & 1, i >> 1);
        uint2 pixel = uint2((base + offset) & int(SEA_SIDE - 1)) + uint2(0, layer * SEA_SIDE);
        float weight = (offset.x == 1 ? f.x : 1.0 - f.x) * (offset.y == 1 ? f.y : 1.0 - f.y);
        a += images[frame->seaWork[0]][pixel] * weight;
        b += images[frame->seaWork[1]][pixel] * weight;
    }
    Wave wave;
    wave.height = a.x;
    wave.slope = a.yz;
    wave.shift = float2(a.w, b.x);
    wave.squeeze = b.yzw;
    return wave;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint layer = id.y / SEA_SIDE;
    uint2 pixel = uint2(id.x, id.y % SEA_SIDE);
    float scale = float(SEA_SIDE) / SEA_TILES[layer];
    float2 texel = float2(pixel);
    Wave wave = waveAt(frame, texel, layer);
    for (int i = 0; i < 3; i++) wave = waveAt(frame, texel - wave.shift * (CHOP * scale), layer);
    float2x2 stretch = float2x2(1.0 + CHOP * wave.squeeze.x, CHOP * wave.squeeze.z, CHOP * wave.squeeze.z, 1.0 + CHOP * wave.squeeze.y);
    float fold = stretch[0][0] * stretch[1][1] - stretch[0][1] * stretch[1][0];
    float open = max(fold, 0.25);
    float2 slope = float2(stretch[1][1] * wave.slope.x - stretch[0][1] * wave.slope.y, stretch[0][0] * wave.slope.y - stretch[1][0] * wave.slope.x) / open;
    slope *= min(1.0, 0.8 / max(length(slope), 1e-4));
    float breaking = smoothstep(0.72, 0.3, fold);
    float before = frame->reset != 0 ? 0.0 : images[frame->sea[layer]][pixel].w;
    float foam = max(breaking, before * exp(-asfloat(push.source) * 0.9));
    images[frame->sea[layer]][pixel] = float4(slope, wave.height, foam);
}
