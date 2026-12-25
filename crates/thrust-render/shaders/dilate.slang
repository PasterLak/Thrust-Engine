#include "common.slang"

bool leftBehind(Frame* frame, float2 uv) {
    int2 center = int2(uv * float2(frame->previousSize));
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 pixel = clamp(center + int2(x, y), int2(0), int2(frame->previousSize) - 1);
            if (isMoving(textures[frame->previousDepth][pixel].r)) return true;
        }
    }
    return false;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float closest = 1e9;
    int2 closestPixel = int2(id.xy);
    bool moving = false;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 pixel = clamp(int2(id.xy) + int2(x, y), int2(0), int2(frame->size) - 1);
            float depth = images[frame->depth][pixel].r;
            moving |= isMoving(depth);
            if (depth < closest) {
                closest = depth;
                closestPixel = pixel;
            }
        }
    }
    float2 motion = images[frame->motion][closestPixel].rg;
    float2 previousUv = pixelUv(frame, id.xy) + motion;
    bool inside = frame->reset == 0 && all(previousUv > 0.0) && all(previousUv < 1.0);
    bool uncovered = inside && !moving && leftBehind(frame, previousUv);
    images[push.target][id.xy] = float4(motion, uncovered ? 1.0 : 0.0, 0.0);
}
