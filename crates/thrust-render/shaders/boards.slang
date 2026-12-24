#include "common.slang"

float4 takePixel(Board* board, int2 place) {
    if (any(place < 0) || place.x >= int(board->width) || place.y >= int(board->height)) return float4(0.0);
    uint packed = board->pixels[place.y * int(board->width) + place.x];
    float4 color = float4(packed & 255, (packed >> 8) & 255, (packed >> 16) & 255, packed >> 24) / 255.0;
    return float4(color.rgb * color.a, color.a);
}

float4 takeSmooth(Board* board, float2 place) {
    float2 corner = floor(place - 0.5);
    float2 share = place - 0.5 - corner;
    int2 first = int2(corner);
    float4 top = lerp(takePixel(board, first), takePixel(board, first + int2(1, 0)), share.x);
    float4 bottom = lerp(takePixel(board, first + int2(0, 1)), takePixel(board, first + int2(1, 1)), share.x);
    return lerp(top, bottom, share.y);
}

float3 meet(Frame* frame, Board* board, float2 uv) {
    float3 direction = primaryDirection(frame, uv);
    float3 normal = cross(board->down, board->right);
    float distance = dot(board->corner - frame->eye, normal) / min(dot(direction, normal), -1e-8);
    float3 local = frame->eye + direction * distance - board->corner;
    return float3(dot(local, board->right) / dot(board->right, board->right), dot(local, board->down) / dot(board->down, board->down),
                  dot(direction, normal) < 0.0 ? distance : -1.0);
}

float openShare(Frame* frame, float2 uv, float distance) {
    float2 place = uv * float2(frame->size) - frame->jitter - 0.5;
    int2 first = int2(floor(place));
    float2 share = place - float2(first);
    float open = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 offset = int2(i & 1, i >> 1);
        int2 pixel = clamp(first + offset, int2(0), int2(frame->size) - 1);
        float2 part = lerp(1.0 - share, share, float2(offset));
        open += images[frame->depth][pixel].r * 1.004 + 0.006 > distance ? part.x * part.y : 0.0;
    }
    return open;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint2 pixel = id.xy + uint2(push.target, push.stepSize);
    if (any(pixel >= frame->outputSize)) return;
    Board* board = frame->boards + push.source;
    float2 texel = 1.0 / float2(frame->outputSize);
    float2 uv = (float2(pixel) + 0.5) * texel;
    float3 middle = meet(frame, board, uv);
    if (middle.z <= 0.0 || any(middle.xy < -0.02) || any(middle.xy > 1.02)) return;
    static const float2 taps[4] = { float2(-0.125, -0.375), float2(0.375, -0.125), float2(-0.375, 0.125), float2(0.125, 0.375) };
    float2 size = float2(board->width, board->height);
    float4 color = float4(0.0);
    for (int i = 0; i < 4; i++) {
        color += takeSmooth(board, meet(frame, board, uv + taps[i] * texel).xy * size);
    }
    color *= 0.25 * board->opacity;
    if (color.a <= 0.0) return;
    color *= openShare(frame, uv, middle.z);
    float4 under = images[frame->screen][pixel];
    images[frame->screen][pixel] = float4(under.rgb * (1.0 - color.a) + color.rgb, under.a);
}
