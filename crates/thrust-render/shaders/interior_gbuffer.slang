#include "interior_pixel.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    float spread = pixelCone(frame, FAR, frame->size.y);
    Hit hit = {};
    if ((frame->features & USE_HELD) != 0) hit = traceClosest(frame, frame->eye, direction, 1.0, MASK_HELD, spread);
    if (!hit.valid) hit = traceClosest(frame, frame->eye, direction, FAR, visibleMask(frame), spread);
    float distance = hit.valid ? hit.distance : FAR;
    float3 position = frame->eye + direction * distance;
    bool moving = false;
    float3 earlier = hit.valid ? earlierPoint(frame, hit, position, moving) : position;
    images[frame->depth][id.xy] = float4(markMoving(distance, moving));
    images[frame->motion][id.xy] = float4(projectPrevious(frame, earlier) - uv, 0.0, 0.0);
    if (!hit.valid) {
        images[frame->normals][id.xy] = float4(0.0);
        images[frame->albedo][id.xy] = float4(0.0);
        images[frame->material][id.xy] = float4(0.0);
        return;
    }
    startNotes(frame, id.xy);
    Surface surface = resolveSurface(frame, hit, frame->eye, direction, spread, true);
    sendNote(frame, id.xy);
    writeRoomPixel(frame, id.xy, surface);
}
