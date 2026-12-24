#ifndef THRUST_GATHER
#define THRUST_GATHER
#include "lights.slang"

Surface struckSurface(Frame* frame, Hit hit, float3 origin, float3 direction, float spread) {
    Surface surface = resolveSurface(frame, hit, origin, direction, spread, false);
    if ((surface.flags & FLAG_LIGHT) != 0) surface.emission = float3(0.0);
    return surface;
}

float3 bounceLight(Frame* frame, Surface surface, inout Random random, out bool known) {
    float3 cached = cachedIndirect(frame, surface, known);
    if (known || (frame->features & USE_BOUNCE) == 0) return cached;
    float3 direction = cosineDirection(surface.normal, random.next2());
    float3 origin = offsetOrigin(surface.position, surface.normal, 1.0);
    Hit hit = traceClosest(frame, origin, direction, 60.0, MASK_CASTERS, 0.05);
    if (!hit.valid) return skyRadiance(frame, direction, 5.0);
    Surface next = struckSurface(frame, hit, origin, direction, 0.1);
    if (frame->steadyLamps == 0) return shadeSecondary(frame, next, skyAmbient(frame, next.normal) * 0.4);
    bool seen;
    float3 last = cachedIndirect(frame, next, seen);
    if (!seen) {
        float3 upward = cosineDirection(next.normal, random.next2());
        float open = traceVisibility(frame, offsetOrigin(next.position, next.normal, 1.0), upward, 150.0);
        last = open > 0.0 ? skyRadiance(frame, upward, 5.0) : float3(0.0);
    }
    float3 light = shadeSecondary(frame, next, last);
    return seen ? light : light + secondLamps(frame, next, next.normal, 0.6, random);
}

float3 struckLight(Frame* frame, Surface surface, inout Random random) {
    bool known;
    float3 light = shadeSecondary(frame, surface, bounceLight(frame, surface, random, known));
    if (known && frame->steadyLamps > 0) return light;
    return light + secondLamps(frame, surface, surface.normal, 0.6, random);
}

float3 gather(Frame* frame, float3 origin, float3 normal, float3 shading, inout Random random) {
    float3 direction = cosineDirection(shading, random.next2());
    if (dot(direction, normal) <= 0.0) direction = reflect(direction, normal);
    Hit hit = traceClosest(frame, origin, direction, 150.0, MASK_CASTERS, 0.02);
    if (hit.valid) {
        Surface surface = struckSurface(frame, hit, origin, direction, 0.05);
        return struckLight(frame, surface, random);
    }
    return skyRadiance(frame, direction, 3.0);
}

#endif
