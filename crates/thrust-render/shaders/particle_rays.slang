#ifndef THRUST_PARTICLE_RAYS
#define THRUST_PARTICLE_RAYS
#include "particle_look.slang"

static bool amongParticles = false;

struct Drifting {
    float3 light;
    float open;
};

bool particlesTraced(Frame* frame) {
    return (frame->particleFlags & PARTICLES_TRACED) != 0;
}

float gapToRay(float3 origin, float3 direction, float limit, float3 from, float3 stride, out float along) {
    float span = dot(stride, stride);
    float turned = dot(stride, direction);
    float3 away = from - origin;
    float ahead = dot(away, direction);
    float apart = span - turned * turned;
    float part = apart > 1e-9 ? saturate((turned * ahead - dot(away, stride)) / apart) : 0.0;
    along = clamp(ahead + turned * part, 0.0, limit);
    if (span > 1e-12) part = saturate((dot(origin - from, stride) + along * turned) / span);
    float3 gap = away + stride * part - direction * along;
    return dot(gap, gap);
}

#ifdef THRUST_NO_RAYS
Drifting particlesAlong(Frame* frame, float3 origin, float3 direction, float limit, bool shines) {
    return { float3(0.0), 1.0 };
}

float particleShade(Frame* frame, float3 origin, float3 direction, float limit) {
    return 1.0;
}
#else
static const uint MASK_PARTICLES = 128;

Drifting throughParticles(Frame* frame, float3 origin, float3 direction, float limit, bool shines, bool shadow) {
    Drifting found = { float3(0.0), 1.0 };
    float3 covering = float3(0.0);
    float covered = 0.0;
    RayDesc ray = { origin, 0.0, direction, limit };
    RayQuery<RAY_FLAG_NONE> query;
    query.TraceRayInline(scene, RAY_FLAG_NONE, MASK_PARTICLES, ray);
    while (query.Proceed()) {
        if (query.CandidateType() != CANDIDATE_PROCEDURAL_PRIMITIVE) continue;
        Particle particle = frame->particles[query.CandidatePrimitiveIndex()];
        ParticleKind kind = frame->particleKinds[particle.look & 255];
        if (shadow && kind.opacity <= 0.0) continue;
        ParticleLook look = lookOf(particle, kind);
        float along;
        float3 swept = particle.velocity * kind.stretch;
        float gap = gapToRay(origin, direction, limit, particle.position - swept, swept, along);
        float cover = saturate(1.0 - gap / max(look.radius * look.radius, 1e-10));
        cover = kind.shape == SHAPE_CHIP ? (cover > 0.0 ? 1.0 : 0.0) : cover * cover;
        cover *= look.strength;
        float opacity = kind.opacity * cover;
        found.open *= 1.0 - opacity;
        if (shadow) {
            if (found.open < 0.01) break;
            continue;
        }
        if (shines || glowOf(particle) == NO_GLOW) found.light += look.tint * (kind.glow * cover);
        covering += look.tint * unpackShine(particle.light) * opacity;
        covered += opacity;
    }
    if (covered > 0.0) found.light += covering * ((1.0 - found.open) / covered);
    return found;
}

Drifting particlesAlong(Frame* frame, float3 origin, float3 direction, float limit, bool shines) {
    if (!particlesTraced(frame)) return { float3(0.0), 1.0 };
    return throughParticles(frame, origin, direction, limit, shines, false);
}

float particleShade(Frame* frame, float3 origin, float3 direction, float limit) {
    if (amongParticles || (frame->particleFlags & PARTICLES_SHADE) == 0) return 1.0;
    return throughParticles(frame, origin, direction, limit, false, true).open;
}
#endif

#endif
