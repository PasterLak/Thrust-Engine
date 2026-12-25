#include "common.slang"

static const float THIN = 0.36;
static const float STANDING_OUT = 0.35;

float heightAt(float2 p) {
    float from = 300.0;
    for (int layer = 0; layer < 4; layer++) {
        RayDesc ray = { push.frame->home + float3(p.x, from, p.y), 0.0, float3(0.0, -1.0, 0.0), 600.0 };
        RayQuery<RAY_FLAG_CULL_NON_OPAQUE> query;
        query.TraceRayInline(scene, RAY_FLAG_NONE, 1, ray);
        query.Proceed();
        if (query.CommittedStatus() != COMMITTED_TRIANGLE_HIT) break;
        from -= query.CommittedRayT();
        uint geometry = query.CommittedInstanceID() + query.CommittedGeometryIndex();
        if ((push.frame->materials[push.frame->geometries[geometry].material].flags & FLAG_CLOTH) == 0) return from;
        from -= 0.01;
    }
    return -100.0;
}

float besideThin(float2 p, float2 aside, float height) {
    float one = heightAt(p + aside);
    if (one > height - STANDING_OUT) return height;
    float other = heightAt(p - aside);
    return other > height - STANDING_OUT ? height : max(one, other);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint step = frame->index & 63;
    uint2 pixel = frame->reset != 0 ? id.xy : id.xy * 8 + uint2(step & 7, step >> 3);
    uint2 size;
    images[frame->shelter].GetDimensions(size.x, size.y);
    float2 p = ((float2(pixel) + 0.5) / float2(size) - 0.5) * SHELTER_EXTENT;
    float height = heightAt(p);
    height = min(besideThin(p, float2(THIN, 0.0), height), besideThin(p, float2(0.0, THIN), height));
    images[frame->shelter][pixel] = float4(height);
}
