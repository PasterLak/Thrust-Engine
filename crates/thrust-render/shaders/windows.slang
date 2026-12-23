#include "panes.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    if (abs(images[frame->material][id.xy].z - WINDOW_KIND) > 0.02) return;
    float3 direction = primaryDirection(frame, pixelUv(frame, id.xy));
    float spread = 2.0 * frame->tanY / float(frame->size.y);
    float distance = images[frame->depth][id.xy].r;
    Hit hit = traceClosest(frame, frame->eye + direction * max(distance - 0.02, 0.0), direction, 0.06, visibleMask(frame), spread);
    if (!hit.valid) return;
    Surface surface = {};
    surface.position = frame->eye + direction * distance;
    surface.normal = decodeOct(images[frame->normals][id.xy].zw);
    surface.shading = surface.normal;
    Pane pane = paneAt(frame, hit);
    if (pane.count == 0) return;
    noting = ((id.x + frame->index * 5u) & 3) == 0 && ((id.y + (frame->index >> 2) * 3u) & 3) == 0;
    shadeWindow(frame, surface, pane, direction, distance, spread);
    float glow = max(max(surface.emission.r, max(surface.emission.g, surface.emission.b)), 1e-4);
    images[frame->normals][id.xy] = float4(encodeOct(surface.shading), encodeOct(surface.normal));
    images[frame->albedo][id.xy] = float4(sqrt(saturate(surface.emission / glow)), 0.04);
    images[frame->material][id.xy] = float4(0.0, sqrt(saturate(glow / 16.0)), WINDOW_KIND, 1.0);
}
