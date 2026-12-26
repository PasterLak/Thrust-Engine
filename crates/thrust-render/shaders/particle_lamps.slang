#include "common.slang"

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    ParticleHead* head = frame->particleHead;
    if (id.x >= head->lampCount) return;
    GlowSpot spot = head->spots[id.x];
    GlowSum sum = head->sums[id.x];
    head->sums[id.x] = {};
    Light light = {};
    light.position = spot.origin;
    light.radius = 1e-3;
    light.profile = 0xffffffff;
    light.cookie = 0xffffffff;
    if (sum.weight > 0 && spot.reach > 0.0) {
        float3 middle = float3(float(sum.x), float(sum.y), float(sum.z)) / float(sum.weight);
        float wide = float(sum.wide) * 3.0 / float(sum.weight);
        float spread = sqrt(max(wide - dot(middle, middle), 0.0)) * spot.reach;
        light.position = spot.origin + middle * spot.reach;
        light.radius = spot.radius;
        light.color = float3(float(sum.red), float(sum.green), float(sum.blue)) * (spot.peak / head->unit);
        light.bulb = max(spread * 0.7, 0.02);
        light.clearance = max(spread, 0.05);
    }
    frame->lights[head->firstLamp + id.x] = light;
}
