#include "scene.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    float spread = 2.0 * frame->tanY / float(frame->size.y);
    Hit hit = traceClosest(frame, frame->eye, direction, FAR, visibleMask(frame), spread);
    float distance = hit.valid ? hit.distance : FAR;
    float3 position = frame->eye + direction * distance;
    float3 earlier = position;
    bool moving = false;
    if (hit.valid) {
        float4 local = float4(hit.local, 1.0);
        GeometryRecord geometry = frame->geometries[hit.geometry];
        if (geometry.earlier != 0) {
            float3* before = (float3*)((uint*)geometry.vertices + geometry.earlier / 4);
            uint* corners = geometry.indices + hit.primitive * 3;
            float2 b = hit.barycentrics;
            local.xyz = before[corners[0]] * (1.0 - b.x - b.y) + before[corners[1]] * b.x + before[corners[2]] * b.y;
        }
        float4* rows = frame->previousTransforms + hit.instance * 3;
        earlier = float3(dot(rows[0], local), dot(rows[1], local), dot(rows[2], local));
        float3 gap = position - earlier;
        moving = frame->instances[hit.instance].kind == 5 && dot(gap, gap) > 1e-6;
    }
    float2 motion = projectPrevious(frame, earlier) - uv;
    images[frame->depth][id.xy] = float4(markMoving(distance, moving));
    images[frame->motion][id.xy] = float4(motion, 0.0, 0.0);
    if (!hit.valid) {
        images[frame->normals][id.xy] = float4(0.0);
        images[frame->albedo][id.xy] = float4(0.0);
        images[frame->material][id.xy] = float4(0.0);
        return;
    }
    noting = ((id.x + frame->index * 5u) & 3) == 0 && ((id.y + (frame->index >> 2) * 3u) & 3) == 0;
    Surface surface = resolveSurface(frame, hit, frame->eye, direction, spread, true);
    if (surface.water && (surface.flags & FLAG_SEA) != 0) {
        lookBelow(frame, surface, direction, spread);
    }
    float glow = max(surface.emission.r, max(surface.emission.g, surface.emission.b));
    glow = glow > 0.002 ? glow : 0.0;
    if (glow > 0.0) surface.albedo = surface.emission / glow;
    bool foliage = (surface.flags & FLAG_LEAFY) != 0;
    float kind = surface.water ? 1.0 : foliage ? 0.5 : (surface.flags & FLAG_WINDOW) != 0 ? WINDOW_KIND : 0.0;
    bool lit = (surface.flags & (FLAG_GLOW | FLAG_PORTAL)) != 0;
    if (STUDIO && (lit || (surface.flags & FLAG_PIT) != 0)) {
        kind = MATTE_KIND;
        surface.metal = lit ? 1.0 : 0.0;
    }
    images[frame->normals][id.xy] = float4(encodeOct(surface.shading), encodeOct(surface.normal));
    images[frame->albedo][id.xy] = float4(sqrt(saturate(surface.albedo)), surface.roughness);
    images[frame->material][id.xy] = float4(surface.metal, sqrt(saturate(glow / 16.0)), kind, surface.occlusion);
}
