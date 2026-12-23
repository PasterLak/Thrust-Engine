#include "lens_common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    int2 corner = int2(id.xy) * int(LENS_TILE);
    if (any(corner >= int2(frame->size))) return;
    float2 fastest = float2(0.0);
    float widest = 0.0;
    for (int y = 1; y < int(LENS_TILE); y += 3) {
        for (int x = 1; x < int(LENS_TILE); x += 3) {
            int2 pixel = min(corner + int2(x, y), int2(frame->size) - 1);
            float2 motion = images[frame->motion][pixel].xy;
            if (dot(motion, motion) > dot(fastest, fastest)) fastest = motion;
            widest = max(widest, blurRadius(frame, images[frame->depth][pixel].r));
        }
    }
    images[frame->lensTiles][id.xy] = float4(fastest, widest, 0.0);
    if (any(id.xy != 0)) return;
    float nearest = FAR;
    for (int i = 0; i < 9; i++) {
        float turn = float(i) * 2.4;
        float2 spot = float2(0.5) + float2(cos(turn), sin(turn) * 1.78) * 0.006 * sqrt(float(i));
        nearest = min(nearest, images[frame->depth][uint2(spot * float2(frame->size))].r);
    }
    float target = 1.0 / clamp(nearest, 0.3, 5000.0);
    float rate = frame->reset != 0 ? 1.0 : 1.0 - exp(-frame->delta * 6.0);
    frame->exposure[1] = lerp(frame->exposure[1], target, rate);
}
