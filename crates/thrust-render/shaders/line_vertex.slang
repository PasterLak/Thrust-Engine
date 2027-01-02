#include "line_draw.slang"

static const float NEAREST = 0.03;
static const uint BENT_PIECES = 16;

float3 joint(Frame* frame, float3 from, float3 to, float part) {
    float2 reach = float2(length(from - frame->eye), length(to - frame->eye));
    float angle = acos(clamp(dot(from - frame->eye, to - frame->eye) / max(reach.x * reach.y, 1e-9), -1.0, 1.0));
    if (angle < 1e-3) return lerp(from, to, part);
    float2 share = reach * sin(float2(part, 1.0 - part) * angle);
    return lerp(from, to, share.x / max(share.x + share.y, 1e-9));
}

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
    Frame* frame = push.frame;
    uint pieces = frame->bend.x > 0.0 ? BENT_PIECES : 1;
    uint item = vertex / (6 * pieces);
    uint piece = vertex / 6 % pieces;
    Line* lines = (Line*)(uint64_t(push.source) | (uint64_t(push.target) << 32));
    Line line = lines[item];
    float2 ahead = float2(dot(line.from - frame->eye, frame->forward), dot(line.to - frame->eye, frame->forward));
    bool seen = max(ahead.x, ahead.y) > NEAREST;
    float3 from = line.from;
    float3 to = line.to;
    if (seen && ahead.x < NEAREST) from = lerp(line.from, line.to, (NEAREST - ahead.x) / (ahead.y - ahead.x));
    if (seen && ahead.y < NEAREST) to = lerp(line.to, line.from, (NEAREST - ahead.y) / (ahead.x - ahead.y));
    bool opens = piece == 0;
    bool closes = piece + 1 == pieces;
    if (pieces > 1) {
        float3 first = opens ? from : joint(frame, from, to, float(piece) / float(pieces));
        to = closes ? to : joint(frame, from, to, float(piece + 1) / float(pieces));
        from = first;
    }
    float2 middle = float2(frame->outputSize) * 0.5;
    float4 start = projectClip(frame, from);
    float4 end = projectClip(frame, to);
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
    float2 shift = (side * across + along * (last ? (closes ? reach : 0.0) : (opens ? -reach : 0.0))) / middle;
    clip.xy += shift * clip.w;
    Stroke corner;
    corner.position = seen ? float4(clip.x, -clip.y, clip.w * 0.5, clip.w) : float4(0.0, 0.0, 0.0, 1.0);
    corner.across = across;
    corner.place = last ? to : from;
    corner.color = color;
    corner.reach = reach;
    return corner;
}
