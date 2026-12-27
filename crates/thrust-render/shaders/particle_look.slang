#ifndef THRUST_PARTICLE_LOOK
#define THRUST_PARTICLE_LOOK
#include "common.slang"

static const uint SHAPE_SOFT = 0;
static const uint SHAPE_STREAK = 1;
static const uint SHAPE_CHIP = 2;
static const uint SHAPE_PUFF = 3;
static const uint SHAPE_TRAIL = 4;
static const uint PARTICLES_TRACED = 1;
static const uint PARTICLES_SHADE = 2;
static const uint PARTICLES_LIGHT = 4;
static const uint NO_GLOW = 255;
static const uint NO_MODEL = 0xffffff;
static const uint NO_TRAIL = 0x7fffffff;
static const uint TRAIL_POINTS = 8;
static const float TRAIL_STEPS = 6.0;

struct ParticleLook {
    float share;
    float seed;
    float radius;
    float strength;
    float3 tint;
};

ParticleLook lookOf(Particle particle, ParticleKind kind) {
    ParticleLook look;
    look.share = saturate(particle.age / particle.life);
    look.seed = float(particle.look >> 8) / 16777215.0;
    look.radius = lerp(kind.size, kind.lastSize, look.share) * (0.7 + 0.6 * look.seed) * 0.5;
    look.strength = saturate((1.0 - look.share) / kind.fade);
    look.tint = lerp(kind.color, kind.lastColor, look.share);
    return look;
}

float3 unpackShine(uint packed) {
    float scale = exp2(float(int(packed >> 27) - 24));
    return float3(float(packed & 511), float((packed >> 9) & 511), float((packed >> 18) & 511)) * scale;
}

bool isResting(Particle particle) {
    return (particle.resting & 1) != 0;
}

uint trailOf(Particle particle) {
    return particle.resting >> 1;
}

uint modelOf(Particle particle) {
    return particle.spare >> 8;
}

uint glowOf(Particle particle) {
    return particle.spare & 255;
}

float trailClock(ParticleKind kind, float age) {
    return age * TRAIL_STEPS / kind.trail;
}

#endif
