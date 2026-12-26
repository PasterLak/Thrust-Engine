#ifndef THRUST_FLOATING
#define THRUST_FLOATING
#include "particle_look.slang"

void turned(float3 position, float size, float angle, float seed, out float4 rows[3]) {
    float height = frac(seed * 91.7) * 2.0 - 1.0;
    float around = frac(seed * 37.3) * 2.0 * PI;
    float flat = sqrt(saturate(1.0 - height * height));
    float3 axis = float3(flat * cos(around), height, flat * sin(around));
    float s = sin(angle);
    float c = cos(angle);
    float3 slope = axis * (1.0 - c);
    rows[0] = float4(float3(slope.x * axis.x + c, slope.x * axis.y - s * axis.z, slope.x * axis.z + s * axis.y) * size, position.x);
    rows[1] = float4(float3(slope.y * axis.x + s * axis.z, slope.y * axis.y + c, slope.y * axis.z - s * axis.x) * size, position.y);
    rows[2] = float4(float3(slope.z * axis.x - s * axis.y, slope.z * axis.y + s * axis.x, slope.z * axis.z + c) * size, position.z);
}

AnimatedInstance particleModel(Frame* frame, InstanceRecord record, out float4 earlier[3]) {
    AnimatedInstance output = {};
    output.flags = 1u << 24;
    for (int row = 0; row < 3; row++) earlier[row] = float4(0.0);
    uint slot = uint(record.motion.x);
    ParticleHead* head = frame->particleHead;
    uint owner = head == nullptr ? 0 : head->modelOwners[slot];
    if (owner == 0 || owner > frame->particleCount) return output;
    Particle particle = frame->particles[owner - 1];
    ParticleKind kind = frame->particleKinds[particle.look & 255];
    if (particle.age >= particle.life || modelOf(particle) != slot || kind.model == 0) return output;
    ParticleLook look = lookOf(particle, kind);
    float size = max(look.radius * 2.0 * look.strength, 1e-4);
    float angle = look.seed * 40.0 + asfloat(particle.light) * kind.spin * (look.seed + 0.5);
    float still = isResting(particle) ? 0.0 : frame->delta;
    turned(particle.position, size, angle, look.seed, output.rows);
    turned(particle.position - particle.velocity * still, size, angle - still * kind.spin * (look.seed + 0.5), look.seed, earlier);
    output.packed = kind.model;
    output.blas = kind.blas;
    return output;
}

AnimatedInstance particleBoxes(Frame* frame, InstanceRecord record) {
    AnimatedInstance output = {};
    output.rows[0].x = 1.0;
    output.rows[1].y = 1.0;
    output.rows[2].z = 1.0;
    output.flags = 1u << 24;
    if ((frame->particleFlags & PARTICLES_TRACED) == 0) return output;
    output.packed = record.packed;
    output.blas = frame->particleHead->shape;
    return output;
}

#endif
