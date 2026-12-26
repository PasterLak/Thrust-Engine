#ifndef THRUST_PRIMARY
#define THRUST_PRIMARY
#include "scene.slang"
#include "clusters.slang"
#include "surfaces.slang"

Hit drawnHit(Frame* frame, uint2 pixel, float3 direction) {
    Hit hit = {};
    uint id = identifiers[frame->visibility].Load(int3(pixel, 0));
    if (id == 0) return hit;
    RasterHead* head = frame->raster;
    ClusterRef found = head->visible[(id - 1) >> 7];
    Cluster cluster = head->clusters[found.cluster];
    AnimatedInstance instance = frame->animated[found.instance];
    hit.geometry = cluster.geometry & CLUSTER_GEOMETRY;
    hit.primitive = cluster.firstTriangle + ((id - 1) & 127);
    hit.instance = found.instance;
    hit.toWorld = float3x4(instance.rows[0], instance.rows[1], instance.rows[2]);
    Triangle triangle = Triangle(frame->geometries[hit.geometry], hit.primitive);
#ifdef THRUST_DIRECT
    held = triangle;
    holding = true;
#endif
    float3 a = place(instance.rows, triangle.a.position) - frame->eye;
    float3 ab = mul(float3x3(hit.toWorld), triangle.b.position - triangle.a.position);
    float3 ac = mul(float3x3(hit.toWorld), triangle.c.position - triangle.a.position);
    float3 p = cross(direction, ac);
    float inverse = 1.0 / dot(ab, p);
    float3 q = cross(-a, ab);
    float2 b = saturate(float2(-dot(a, p), dot(direction, q)) * inverse);
    b /= max(b.x + b.y, 1.0);
    hit.barycentrics = b;
    hit.distance = dot(ac, q) * inverse;
    hit.valid = hit.distance > 0.0 && hit.distance < FAR;
    hit.local = triangle.a.position * (1.0 - b.x - b.y) + triangle.b.position * b.x + triangle.c.position * b.y;
    return hit;
}

Hit primaryHit(Frame* frame, uint2 pixel, float3 eye, float3 direction, float spread) {
#ifdef THRUST_DIRECT
    return drawnHit(frame, pixel, direction);
#else
    if (frame->raster == nullptr) return traceClosest(frame, eye, direction, FAR, visibleMask(frame), spread);
    Hit drawn = drawnHit(frame, pixel, direction);
    if (!mayTrace(frame, pixel, drawn.valid ? drawn.distance : FAR)) return drawn;
    Hit traced = traceClosest(frame, eye, direction, drawn.valid ? drawn.distance : FAR, TRACED_BIT >> 24, spread);
    return traced.valid ? traced : drawn;
#endif
}

float3 earlierPoint(Frame* frame, Hit hit, float3 position, out bool moving) {
    float4 local = float4(hit.local, 1.0);
    GeometryRecord geometry = frame->geometries[hit.geometry];
    if (geometry.earlier != 0) {
        float3* before = (float3*)((uint*)geometry.vertices + geometry.earlier / 4);
        uint* corners = geometry.indices + hit.primitive * 3;
        float2 b = hit.barycentrics;
        local.xyz = before[corners[0]] * (1.0 - b.x - b.y) + before[corners[1]] * b.x + before[corners[2]] * b.y;
    }
    float4* rows = frame->previousTransforms + hit.instance * 3;
    float3 earlier = float3(dot(rows[0], local), dot(rows[1], local), dot(rows[2], local));
    float3 gap = position - earlier;
    uint kind = frame->instances[hit.instance].kind;
    moving = (kind == 5 || kind == 9) && dot(gap, gap) > 1e-6;
    return earlier;
}

void unloadGlow(inout Surface surface, inout float glow) {
    if (finished(surface.finish, FINISH_GILDED)) {
        glow /= max(max(surface.albedo.r, max(surface.albedo.g, surface.albedo.b)), 1e-4);
    } else if (glow > 0.0) {
        surface.albedo = surface.emission / glow;
    }
}

Primary resolvePrimary(Frame* frame, uint2 pixel, float2 uv, float3 direction) {
    float spread = pixelCone(frame, FAR, frame->size.y);
    Hit hit = primaryHit(frame, pixel, frame->eye, direction, spread);
    float distance = hit.valid ? hit.distance : FAR;
    float3 position = frame->eye + direction * distance;
    bool moving = false;
    float3 earlier = hit.valid ? earlierPoint(frame, hit, position, moving) : position;
    float2 motion = projectPrevious(frame, earlier) - uv;
    images[frame->depth][pixel] = float4(markMoving(distance, moving));
    images[frame->motion][pixel] = float4(motion, 0.0, 0.0);
    Primary primary = {};
    primary.distance = distance;
    if (!hit.valid) return primary;
    startNotes(frame, pixel);
    Surface surface = resolveSeen(frame, hit, frame->eye, direction, spread);
    sendNote(frame, pixel);
    float glow = max(surface.emission.r, max(surface.emission.g, surface.emission.b));
    glow = glow > 0.002 ? glow : 0.0;
    unloadGlow(surface, glow);
    bool foliage = has(surface.flags, FLAG_LEAFY);
    float kind = surface.water ? 1.0 : foliage ? 0.5 : has(surface.flags, FLAG_WINDOW) ? WINDOW_KIND : surface.snow > 0.5 ? SNOW_KIND : finished(surface.finish, FINISH_GILDED) ? GILDED_KIND : 0.0;
    primary.shading = surface.shading;
    primary.normal = surface.normal;
    primary.albedo = saturate(surface.albedo);
    primary.roughness = surface.roughness;
    primary.metal = surface.metal;
    primary.glow = min(glow, 16.0);
    primary.kind = kind;
    primary.occlusion = surface.occlusion;
    return primary;
}

void storePrimary(Frame* frame, uint2 pixel, Primary primary) {
    if (primary.distance >= FAR) {
        images[frame->normals][pixel] = float4(0.0);
        images[frame->albedo][pixel] = float4(0.0);
        images[frame->material][pixel] = float4(0.0);
        return;
    }
    images[frame->normals][pixel] = float4(encodeOct(primary.shading), encodeOct(primary.normal));
    images[frame->albedo][pixel] = float4(sqrt(primary.albedo), primary.roughness);
    images[frame->material][pixel] = float4(primary.metal, sqrt(primary.glow / 16.0), primary.kind, primary.occlusion);
}

#endif
