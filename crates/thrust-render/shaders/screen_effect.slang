#include "common.slang"

struct EffectRecord {
    float4 values[2];
    uint source;
    uint target;
    uint2 size;
};

namespace own {
#include "dialect.slang"

struct Pixel {
    float3 color;
    float3 view;
    float3 place;
    float2 uv;
    float2 size;
    float away;
    float time;
};

struct Values {
    float4 values[2];
};

static Values effect;
static uint shown;
static float2 extent;

float3 picture(float2 uv) {
    uint2 whole;
    textures[shown].GetDimensions(whole.x, whole.y);
    float2 place = clamp(uv * extent, 0.5, extent - 0.5);
    return textures[shown].SampleLevel(samplers[1], place / float2(whole), 0.0).rgb;
}

float away(float2 uv) {
    Frame* frame = push.frame;
    return images[frame->depth][uint2(saturate(uv) * (float2(frame->size) - 0.5))].r;
}

float3 facing(float2 uv) {
    Frame* frame = push.frame;
    return decodeOct(images[frame->normals][uint2(saturate(uv) * (float2(frame->size) - 0.5))].xy);
}

#include "own_effect.slang"
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    EffectRecord record = *(EffectRecord*)(uint64_t(push.source) | uint64_t(push.target) << 32);
    if (any(id.xy >= record.size)) return;
    float4 before = images[record.source][id.xy];
    own::effect.values = record.values;
    own::shown = record.source;
    own::extent = float2(record.size);
    own::Pixel pixel;
    pixel.color = before.rgb;
    pixel.size = float2(record.size);
    pixel.uv = (float2(id.xy) + 0.5) / pixel.size;
    pixel.view = primaryDirection(frame, pixel.uv);
    pixel.away = own::away(pixel.uv);
    pixel.place = primaryOrigin(frame, pixel.uv) + pixel.view * pixel.away;
    pixel.time = frame->time;
    images[record.target][id.xy] = float4(max(own::paint(pixel), 0.0), before.a);
}
