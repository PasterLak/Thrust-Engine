#ifndef THRUST_GATHER
#define THRUST_GATHER
#include "lights.slang"

#ifndef THRUST_SINGLE_BOUNCE
static const bool SINGLE_BOUNCE = false;
#endif

Surface struckSurface(Frame* frame, Hit hit, float3 origin, float3 direction, float spread) {
    Surface surface = resolveSurface(frame, hit, origin, direction, spread, false);
    if ((surface.flags & FLAG_LIGHT) != 0 || finished(surface.finish, FINISH_LIT)) surface.emission = float3(0.0);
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

float3 bouncedLight(Frame* frame, Hit first, float3 origin, float3 direction, inout Random random, out Surface nearest) {
    nearest = {};
    float3 sum = float3(0.0);
    float3 kept = float3(1.0);
    Hit hit = first;
    [loop]
    for (int bounce = 0; bounce < 2; bounce++) {
        Surface surface = struckSurface(frame, hit, origin, direction, bounce == 0 ? 0.05 : 0.1);
        if (bounce == 0) nearest = surface;
        bool known;
        bool steady = frame->steadyLamps > 0;
        float3 around = cachedIndirect(frame, surface, known);
        bool onward = !SINGLE_BOUNCE && bounce == 0 && !known && (frame->features & USE_BOUNCE) != 0;
        if (bounce == 1) {
            if (!steady) around = skyAmbient(frame, surface.normal) * 0.4;
            else if (!known) {
                float3 upward = cosineDirection(surface.normal, random.next2());
                float open = traceVisibility(frame, offsetOrigin(surface.position, surface.normal, 1.0), upward, 150.0);
                around = open > 0.0 ? skyRadiance(frame, upward, 5.0) : float3(0.0);
            }
        }
        float3 light = shadeSecondary(frame, surface, onward ? float3(0.0) : around);
        if (bounce == 0 ? !(known && steady) : !known && steady) light += secondLamps(frame, surface, surface.normal, 0.6, random);
        sum += kept * light;
        if (!onward) break;
        kept = secondaryColor(surface);
        direction = cosineDirection(surface.normal, random.next2());
        origin = offsetOrigin(surface.position, surface.normal, 1.0);
        hit = traceClosest(frame, origin, direction, 60.0, MASK_CASTERS, 0.05);
        if (!hit.valid) {
            sum += kept * skyRadiance(frame, direction, 5.0);
            break;
        }
    }
    return sum;
}

#endif
