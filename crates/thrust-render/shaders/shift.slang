#include "common.slang"

struct ShiftPush {
    InstanceRecord* instances;
    Particle* particles;
    float3 way;
    uint instanceCount;
    uint particleCount;
    uint trailCount;
    ParticleTrail* trails;
};

[[vk::push_constant]] ConstantBuffer<ShiftPush> shift;

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    if (id.x < shift.instanceCount) {
        for (int axis = 0; axis < 3; axis++) shift.instances[id.x].rows[axis].w -= shift.way[axis];
    }
    if (id.x < shift.particleCount) shift.particles[id.x].position -= shift.way;
    if (id.x < shift.trailCount) {
        for (uint i = 0; i < 8; i++) shift.trails[id.x].points[i] -= shift.way;
    }
}
