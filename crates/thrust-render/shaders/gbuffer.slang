#include "brushed.slang"
#include "hair.slang"
#include "clusters.slang"
#include "skin_light.slang"
#include "skin_detail.slang"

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
    if (frame->raster == nullptr) return traceClosest(frame, eye, direction, FAR, visibleMask(frame), spread);
    Hit drawn = drawnHit(frame, pixel, direction);
    if (!mayTrace(frame, pixel, drawn.valid ? drawn.distance : FAR)) return drawn;
    Hit traced = traceClosest(frame, eye, direction, drawn.valid ? drawn.distance : FAR, TRACED_BIT >> 24, spread);
    return traced.valid ? traced : drawn;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float2 uv = pixelUv(frame, id.xy);
    float3 direction = primaryDirection(frame, uv);
    float3 eye = primaryOrigin(frame, uv);
    float spread = pixelCone(frame, FAR, frame->size.y);
    Hit hit = {};
    if (!isHidden(frame, uv)) hit = primaryHit(frame, id.xy, eye, direction, spread);
    float distance = hit.valid ? hit.distance : FAR;
    spread = pixelCone(frame, distance, frame->size.y);
    float3 position = eye + direction * distance;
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
    startNotes(frame, id.xy);
    Surface surface = resolveSeen(frame, hit, eye, direction, spread);
    sendNote(frame, id.xy);
    float glow = max(surface.emission.r, max(surface.emission.g, surface.emission.b));
    glow = glow > 0.002 ? glow : 0.0;
    if (glow > 0.0) surface.albedo = surface.emission / glow;
    bool foliage = (surface.flags & FLAG_LEAFY) != 0;
    float kind = surface.water ? 1.0 : foliage ? 0.5 : (surface.flags & FLAG_WINDOW) != 0 ? WINDOW_KIND : surface.snow > 0.5 ? SNOW_KIND : 0.0;
    if ((surface.flags & FLAG_GLASS) != 0) kind = GLASS_KIND;
    if ((surface.flags & FLAG_SKIN) != 0 && surface.snow < 0.5) {
        GeometryRecord drawn = frame->geometries[hit.geometry];
        kind = SKIN_KIND;
        applySkin(frame, surface, hit, distance * spread / max(abs(dot(surface.normal, direction)), 0.15), true);
        surface.metal = packScatter(frame->materials[drawn.material].scatter * length(hit.toWorld[0].xyz));
    }
    if ((surface.flags & FLAG_LAYERED) != 0 && kind == 0.0) {
        Layers layers = layersOf(frame->materials[frame->geometries[hit.geometry].material]);
        if (layers.coat + layers.sheen > 0.0) {
            kind = layers.sheen > 0.0 ? SHEEN_KIND : COAT_KIND;
            surface.metal = packLayers(surface.metal, layers);
        } else if (isHair(layers)) {
            Random dither = Random(id.xy, frame->index, 61);
            kind = HAIR_KIND;
            surface.albedo *= strandTone(frame, hit);
            surface.metal = packStrand(surface.shading, groovesAt(frame, hit, surface.shading), dither.next());
        } else {
            Random dither = Random(id.xy, frame->index, 61);
            float3 along = groovesAt(frame, hit, surface.shading);
            if (layers.brushed < 0.0) along = cross(surface.shading, along);
            kind = surface.metal > 0.5 ? BRUSHED_METAL_KIND : BRUSHED_KIND;
            surface.metal = packGrooves(surface.shading, along, abs(layers.brushed), dither.next());
        }
    }
    bool lit = (surface.flags & (FLAG_GLOW | FLAG_PORTAL)) != 0;
    if (STUDIO && (lit || (surface.flags & FLAG_PIT) != 0)) {
        kind = MATTE_KIND;
        surface.metal = lit ? 1.0 : 0.0;
    }
    images[frame->normals][id.xy] = float4(encodeOct(surface.shading), encodeOct(surface.normal));
    images[frame->albedo][id.xy] = float4(sqrt(saturate(surface.albedo)), surface.roughness);
    images[frame->material][id.xy] = float4(surface.metal, sqrt(saturate(glow / 16.0)), kind, surface.occlusion);
}
