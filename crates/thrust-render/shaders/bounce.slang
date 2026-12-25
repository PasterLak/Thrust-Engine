#ifndef THRUST_BOUNCE
#define THRUST_BOUNCE
#include "scene.slang"
#include "gather_cells.slang"

#ifndef THRUST_SINGLE_BOUNCE
#define THRUST_SINGLE_BOUNCE
static const bool SINGLE_BOUNCE = false;
#endif

float3 bounceLight(Frame* frame, Surface surface, inout Random random) {
    bool known;
    float3 cached = cachedIndirect(frame, surface, known);
    if (SINGLE_BOUNCE || known || (frame->features & USE_BOUNCE) == 0) return cached;
    float3 direction = cosineDirection(surface.normal, random.next2());
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    Hit hit = traceClosest(frame, origin, direction, 60.0, MASK_CASTERS, 0.05);
    if (!hit.valid) return skyRadiance(frame, direction, 5.0);
    Surface next = resolveSurface(frame, hit, origin, direction, 0.1, false);
    return shadeSecondary(frame, next, skyAmbient(frame, next.normal) * 0.4);
}

float3 gather(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    if (hit.valid) {
        Surface surface = resolveSurface(frame, hit, origin, direction, 0.05, false);
        return shadeSecondary(frame, surface, bounceLight(frame, surface, random)) + surface.albedo * allLamps(frame, surface.position, surface.normal) * 0.6;
    }
    return skyRadiance(frame, direction, 3.0);
}

#endif
