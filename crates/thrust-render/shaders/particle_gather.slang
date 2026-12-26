#include "particle_look.slang"

void addGlow(Frame* frame, Particle particle, ParticleKind kind, ParticleLook look) {
    ParticleHead* head = frame->particleHead;
    uint slot = glowOf(particle);
    if (slot >= head->lampCount || kind.glow <= 0.0) return;
    GlowSpot spot = head->spots[slot];
    if (spot.reach <= 0.0) return;
    float swept = length(particle.velocity) * kind.stretch;
    float area = look.radius * (look.radius + swept * 2.0 / PI) / 3.0;
    float3 light = saturate(look.tint * (kind.glow * look.strength * area / spot.peak));
    float weight = max(light.r, max(light.g, light.b));
    float3 offset = clamp((particle.position - spot.origin) / spot.reach, -1.0, 1.0);
    float unit = head->unit;
    GlowSum* sum = head->sums + slot;
    InterlockedAdd(sum->red, uint(light.r * unit));
    InterlockedAdd(sum->green, uint(light.g * unit));
    InterlockedAdd(sum->blue, uint(light.b * unit));
    InterlockedAdd(sum->weight, uint(weight * unit));
    InterlockedAdd(sum->x, int(offset.x * weight * unit));
    InterlockedAdd(sum->y, int(offset.y * weight * unit));
    InterlockedAdd(sum->z, int(offset.z * weight * unit));
    InterlockedAdd(sum->wide, uint(dot(offset, offset) / 3.0 * weight * unit));
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (id.x >= frame->particleCount) return;
    ParticleHead* head = frame->particleHead;
    Particle particle = frame->particles[id.x];
    ParticleKind kind = frame->particleKinds[particle.look & 255];
    bool alive = particle.age < particle.life && kind.model == 0;
    ParticleLook look = lookOf(particle, kind);
    if (alive) addGlow(frame, particle, kind, look);
    if ((frame->particleFlags & PARTICLES_TRACED) == 0) return;
    ParticleBox box;
    float3 tail = particle.position - particle.velocity * kind.stretch;
    box.low = min(particle.position, tail) - look.radius;
    box.high = max(particle.position, tail) + look.radius;
    if (!alive) box.low = asfloat(uint3(0x7fc00000));
    head->boxes[id.x] = box;
}
