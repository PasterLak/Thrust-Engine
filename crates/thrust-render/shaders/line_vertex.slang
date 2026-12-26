#include "line_draw.slang"

static const float NEAREST = 0.03;

struct Line {
    float3 from;
    uint color;
    float3 to;
    float width;
};

[shader("vertex")]
Stroke main(uint vertex: SV_VulkanVertexID) {
    static const uint PLACES[6] = { 0, 1, 2, 2, 1, 3 };
    uint i = PLACES[vertex % 6];
    uint item = vertex / 6;
    Frame* frame = push.frame;
    Line* lines = (Line*)(uint64_t(push.source) | (uint64_t(push.target) << 32));
    Line line = lines[item];
    float2 ahead = float2(dot(line.from - frame->eye, frame->forward), dot(line.to - frame->eye, frame->forward));
    bool seen = max(ahead.x, ahead.y) > NEAREST;
    float3 from = line.from;
    float3 to = line.to;
    if (seen && ahead.x < NEAREST) from = lerp(line.from, line.to, (NEAREST - ahead.x) / (ahead.y - ahead.x));
    if (seen && ahead.y < NEAREST) to = lerp(line.to, line.from, (NEAREST - ahead.y) / (ahead.x - ahead.y));
    float2 middle = float2(frame->outputSize) * 0.5;
    float4 start = transform(frame->viewProjection, from);
    float4 end = transform(frame->viewProjection, to);
    float2 swept = (end.xy / end.w - start.xy / start.w) * middle;
    float size = length(swept);
    float2 along = size > 1e-4 ? swept / size : float2(1.0, 0.0);
    float2 side = float2(-along.y, along.x);
    float reach = line.width * 0.5;
    float wide = reach + 1.0;
    float4 color = float4(line.color & 255, (line.color >> 8) & 255, (line.color >> 16) & 255, line.color >> 24) / 255.0;
    bool last = (i >> 1) != 0;
    float across = (i & 1) != 0 ? wide : -wide;
    float4 clip = last ? end : start;
    float2 shift = (side * across + along * (last ? reach : -reach)) / middle;
    clip.xy += shift * clip.w;
    Stroke corner;
    corner.position = seen ? float4(clip.x, -clip.y, clip.w * 0.5, clip.w) : float4(0.0, 0.0, 0.0, 1.0);
    corner.across = across;
    corner.place = last ? to : from;
    corner.color = color;
    corner.reach = reach;
    return corner;
}
