#include "flow_common.slang"

void leave(Frame* frame, float2 uv, float distance, int2 source, uint origin) {
    int2 place = int2(floor(uv * float2(frame->size)));
    if (any(place < 0) || any(place >= int2(frame->size))) return;
    uint flow = packFlow(distance, place - source, origin);
    InterlockedMin(between()->field[place.y * frame->size.x + place.x], flow);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (all(id.xy < frame->size)) {
        if (push.stepSize == 0) {
            between()->field[id.y * frame->size.x + id.x] = EMPTY;
            return;
        }
        float2 motion = images[frame->motion][id.xy].rg;
        float2 uv = (float2(id.xy) + 0.5) / float2(frame->size);
        leave(frame, uv + motion * 0.5, images[frame->depth][id.xy].r, int2(id.xy), 0);
    }
    Frame* before = (Frame*)between()->before;
    if (push.stepSize == 0 || any(id.xy >= before->size)) return;
    float distance = images[frame->previousDepth][id.xy].r;
    if (isMoving(distance)) return;
    float2 uv = (float2(id.xy) + 0.5) / float2(before->size);
    float3 position = primaryOrigin(before, uv) + primaryDirection(before, uv) * distance;
    float2 now = projectNow(frame, position);
    leave(frame, (uv + now) * 0.5, distance, int2(uv * float2(frame->size)), OLD_FRAME);
}
