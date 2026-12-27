#include "common.slang"

static const uint CLEAR = 0;
static const uint PLACE = 1;
static const uint COVER = 2;

uint2 unpackPair(uint packed) {
    return uint2(packed & 0xffff, packed >> 16);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (push.filterShadow == CLEAR) {
        images[push.target][id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        return;
    }
    if (push.filterShadow == PLACE) {
        if (all(id.xy < frame->outputSize)) images[push.target][id.xy + unpackPair(push.stepSize)] = images[push.source][id.xy];
        return;
    }
    uint2 size = unpackPair(push.source);
    if (any(id.xy >= size)) return;
    float4 color = images[push.target][id.xy];
    uint2 panel = unpackPair(push.stepSize);
    images[push.target][id.xy] = float4(blendOverlay(frame, id.xy, (size - panel) / 2, panel, color.rgb), color.a);
}
