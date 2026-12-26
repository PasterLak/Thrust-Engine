#include "glass_common.slang"
#include "kept_light.slang"
#include "volumes.slang"
#include "fogging.slang"

static const int MOST_CROSSINGS = 8;
static const int FROSTED = 4;

float3 softLight(Frame* frame, float3 start, float3 normal, float3 shading, int rays, inout Random random) {
    float3 sum = float3(0.0);
    float limit = 4.0 / max(frame->exposure[0], 1e-3);
    [loop]
    for (int i = 0; i < rays; i++) {
        float3 direction = cosineDirection(shading, random.next2());
        if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
        Hit hit = traceClosest(frame, start, direction, 150.0, MASK_CASTERS, 0.02);
        float3 found;
        if (hit.valid) {
            Surface surface = struckSurface(frame, hit, start, direction, 0.05);
            bool known;
            float3 indirect = cachedIndirect(frame, surface, known);
            if (!known && frame->steadyLamps > 0) {
                float3 upward = cosineDirection(surface.normal, random.next2());
                float open = traceVisibility(frame, offsetOrigin(surface.position, surface.normal, 1.0), upward, 150.0);
                indirect = skyRadiance(frame, upward, 5.0) * open;
            }
            found = shadeSecondary(frame, surface, indirect);
            if (!known) found += secondLamps(frame, surface, surface.normal, 0.6, random);
        } else {
            found = skyRadiance(frame, direction, 3.0);
        }
        sum += found * (min(1.0, limit / max(luminance(found), 1e-6)) / float(rays));
    }
    return sum;
}

float3 seenLight(Frame* frame, Hit hit, float3 origin, float3 direction, float travelled, float spread, int rays, bool renews, inout Random random) {
    if (!hit.valid) return celestial(frame, direction, true);
    Surface surface = resolveSurface(frame, hit, origin, direction, spread, true);
    bool known;
    float3 light = cachedIndirect(frame, surface, known);
    float3 start = offsetOrigin(surface.position, surface.normal, 1.0);
    bool indoors = frame->steadyLamps > 0 && frame->keptLight != nullptr;
    if (!known && indoors) light = keptLight(frame, surface, renews, random);
    if (!known && !indoors) light = softLight(frame, start, surface.normal, surface.shading, rays, random);
    light = shadeSecondary(frame, surface, light);
    if (!known) light += indoors ? seenLamps(frame, surface, surface.shading, uint(rays), random) : secondLamps(frame, surface, surface.shading, 1.0, random);
    return applyFog(frame, light, direction, travelled + hit.distance);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    if (abs(images[frame->material][id.xy].z - GLASS_KIND) > 0.005) return;
    Random random = Random(id.xy, frame->index, 53);
    float2 uv = pixelUv(frame, id.xy);
    int rays = isAside(frame, uv) ? 1 : 3;
    float3 first = primaryDirection(frame, uv);
    float distance = images[frame->depth][id.xy].r;
    float spread = pixelCone(frame, distance, frame->size.y);
    float3 eye = primaryOrigin(frame, uv);
    float3 origin = eye + first * max(distance * 0.998 - 0.01, 0.0);
    Hit hit = traceClosest(frame, origin, first, FAR, visibleMask(frame), spread);
    if (!isGlass(frame, hit)) {
        origin = eye;
        hit = traceClosest(frame, origin, first, FAR, visibleMask(frame), spread);
    }
    bool renews = renewsLight(frame, id.xy);
    float3 color = float3(0.0);
    if (isGlass(frame, hit)) {
        Crossing entry = crossingAt(frame, hit, origin, first);
        uint mask = MASK_ALL & ~4u;
        int branches = entry.roughness > 0.1 ? 1 + (rays == 1 ? FROSTED / 2 : FROSTED) : 2;
        [loop]
        for (int branch = 0; branch < branches; branch++) {
            float3 facet = glassFacet(entry, first, random.next2());
            float share = glassMirror(entry, first, facet);
            float3 kept = branch == 0 ? float3(share) : entry.tint * ((1.0 - share) / float(branches - 1));
            float3 start;
            float3 direction = branch == 0 ? mirrorAt(entry, first, facet, start) : passAt(entry, first, facet, start);
            Hit seen;
            float travelled = 0.0;
            for (int i = 0; i < MOST_CROSSINGS; i++) {
                seen = traceClosest(frame, start, direction, FAR, mask, spread);
                bool mirror = isMirror(frame, seen);
                if (!mirror && !isGlass(frame, seen)) break;
                Crossing crossing = crossingAt(frame, seen, start, direction);
                float3 bent = glassFacet(crossing, direction, random.next2());
                float lost = glassMirror(crossing, direction, bent);
                travelled += seen.distance;
                if (mirror || lost >= 1.0) {
                    direction = mirrorAt(crossing, direction, bent, start);
                    if (mirror) kept *= crossing.metal;
                } else {
                    direction = passAt(crossing, direction, bent, start);
                    kept *= crossing.tint * (1.0 - lost);
                }
            }
            if (max(kept.r, max(kept.g, kept.b)) > 0.002 && !isGlass(frame, seen)) {
                int needed = clamp(int(ceil(luminance(kept) * float(rays) * 1.2)), 1, rays);
                Drifting drifting = particlesAlong(frame, start, direction, seen.valid ? seen.distance : 500.0, true);
                color += kept * (drifting.light + drifting.open * seenLight(frame, seen, start, direction, travelled, spread, needed, renews && branch == 1, random));
            }
        }
    }
    if (any(isnan(color)) || any(isinf(color))) color = float3(0.0);
    Random grain = Random(id.xy, frame->index, 31);
    color = addVolumes(frame, applyFog(frame, color, first, distance), eye, first, distance, grain.next(), frame->volumeCount);
    images[frame->hdr][id.xy] = float4(applyVolume(frame, color, uv, distance), 1.0);
}
