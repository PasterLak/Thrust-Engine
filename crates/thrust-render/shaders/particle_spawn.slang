#include "particle_look.slang"

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    Burst burst = frame->particleBursts[push.source];
    if (id.x >= burst.count) return;
    Random random = Random(uint2(id.x & 8191, id.x >> 13), frame->index, 101 + push.source);
    float turn = random.next() * 2.0 * PI;
    float cosine = lerp(1.0, cos(burst.spread), random.next());
    float sine = sqrt(saturate(1.0 - cosine * cosine));
    float3 t, b;
    basis(burst.direction, t, b);
    float3 direction = burst.direction * cosine + (t * cos(turn) + b * sin(turn)) * sine;
    float height = random.next() * 2.0 - 1.0;
    float angle = random.next() * 2.0 * PI;
    float around = sqrt(saturate(1.0 - height * height));
    float3 offset = float3(around * cos(angle), height, around * sin(angle)) * (burst.radius * pow(random.next(), 1.0 / 3.0));
    Particle particle;
    particle.velocity = direction * lerp(burst.speed.x, burst.speed.y, random.next());
    particle.position = burst.position + offset + particle.velocity * (frame->delta * random.next());
    particle.life = max(lerp(burst.life.x, burst.life.y, random.next()), 1e-3);
    particle.age = 0.0;
    particle.look = burst.kind | (uint(random.next() * 16777215.0) << 8);
    particle.light = 0;
    ParticleHead* head = frame->particleHead;
    uint place = (burst.first + id.x) % burst.capacity;
    uint trail = NO_TRAIL;
    uint model = NO_MODEL;
    if (head != nullptr && burst.firstTrail != 0xffffffff) {
        trail = (burst.firstTrail + id.x) % head->trailCount;
        head->trailOwners[trail] = place + 1;
        for (uint i = 0; i < TRAIL_POINTS; i++) head->trails[trail].points[i] = particle.position;
    }
    if (head != nullptr && burst.firstModel != 0xffffffff) {
        model = (burst.firstModel + id.x) % head->modelCount;
        head->modelOwners[model] = place + 1;
    }
    particle.resting = trail << 1;
    particle.spare = (burst.lamp & 255) | model << 8;
    frame->particles[place] = particle;
}
