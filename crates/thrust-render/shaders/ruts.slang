#ifndef THRUST_RUTS
#define THRUST_RUTS
#include "common.slang"

static const float RUT_HALF = 0.32;
static const float RUT_STUBBLE = 0.012;

bool rutted(Frame* frame, float3 p, float radius) {
    uint node = 0;
    while (node < frame->decalNodeCount) {
        LampNode found = frame->decalNodes[node];
        bool inside = all(p + radius >= found.low) && all(p - radius <= found.high);
        node = inside ? node + 1 : found.next;
        if (!inside || found.lamp == 0xffffffff) continue;
        Decal decal = frame->decals[found.lamp];
        if (decal.opacity < 0.3 || frame->materials[decal.material].verge <= 0.0) continue;
        if (radius > 0.0) return true;
        float4 place = float4(p, 1.0);
        float3 local = float3(dot(decal.rows[0], place), dot(decal.rows[1], place), dot(decal.rows[2], place));
        if (abs(local.x) > RUT_HALF || any(abs(local.yz) > 0.5)) continue;
        if (local.z / length(decal.rows[2].xyz) > RUT_STUBBLE) return true;
    }
    return false;
}

#endif
