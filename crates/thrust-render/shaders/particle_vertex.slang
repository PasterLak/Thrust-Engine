#include "particle_draw.slang"

static const float NEAREST = 0.08;
static const float THINNEST = 0.6;

Corner drawTrail(Frame* frame, uint vertex) {
    static const uint SEGMENTS = TRAIL_POINTS - 1;
    static const uint2 PLACES[6] = { uint2(0, 0), uint2(1, 0), uint2(0, 1), uint2(0, 1), uint2(1, 0), uint2(1, 1) };
    Corner corner = {};
    corner.position = float4(0.0, 0.0, 0.0, 1.0);
    ParticleHead* head = frame->particleHead;
    uint slot = vertex / (6 * SEGMENTS);
    uint owner = head->trailOwners[slot];
    if (owner == 0 || owner > frame->particleCount) return corner;
    Particle particle = frame->particles[owner - 1];
    ParticleKind kind = frame->particleKinds[particle.look & 255];
    if (particle.age >= particle.life || trailOf(particle) != slot || kind.trail <= 0.0) return corner;
    ParticleLook look = lookOf(particle, kind);
    float clock = trailClock(kind, particle.age);
    uint now = uint(clock);
    float part = clock - float(now);
    float3 points[TRAIL_POINTS];
    points[0] = particle.position;
    for (uint i = 1; i < TRAIL_POINTS; i++) points[i] = head->trails[slot].points[(now + TRAIL_POINTS + 1 - i) % TRAIL_POINTS];
    points[SEGMENTS] = lerp(points[SEGMENTS], points[SEGMENTS - 1], part);
    uint2 place = PLACES[vertex % 6];
    uint joint = (vertex / 6) % SEGMENTS + place.y;
    float along = joint == 0 ? 0.0 : min((float(joint) - 1.0 + part) / TRAIL_STEPS, 1.0);
    float3 position = points[joint];
    float3 heading = points[max(joint, 1) - 1] - points[min(joint + 1, SEGMENTS)];
    float3 away = position - frame->eye;
    float ahead = dot(away, frame->forward);
    float3 side = cross(heading, away);
    if (dot(side, side) < 1e-14) side = frame->right;
    float radius = look.radius * (1.0 - 0.6 * along);
    float shown = max(radius, ahead * pixelCone(frame, ahead, frame->size.y) * THINNEST);
    float strength = look.strength * radius / max(shown, 1e-6);
    float4 clip = projectClip(frame, position + normalize(side) * (shown * (float(place.x) * 2.0 - 1.0)));
    float2 shift = frame->jitter * -2.0 / float2(frame->size);
    float3 middle = points[(vertex / 6) % SEGMENTS];
    if (dot(middle - frame->eye, frame->forward) <= NEAREST || dot(points[(vertex / 6) % SEGMENTS + 1] - frame->eye, frame->forward) <= NEAREST) return corner;
    corner.position = float4(clip.x + shift.x * clip.w, -clip.y + shift.y * clip.w, clip.w * 0.5, clip.w);
    corner.place = float2(float(place.x) * 2.0 - 1.0, along);
    corner.color = look.tint * (kind.glow + (kind.model != 0 ? 0.0 : 1.0) * unpackLight(particle.light) * kind.opacity) * strength;
    corner.opacity = kind.opacity * strength;
    corner.distance = seenFrom(frame, frame->eye, position);
    corner.depth = max(shown, 0.02);
    corner.shape = SHAPE_TRAIL;
    corner.center = position;
    corner.size = shown;
    return corner;
}

[shader("vertex")]
Corner main(uint vertex: SV_VulkanVertexID) {
    static const uint PLACES[6] = { 0, 1, 2, 2, 1, 3 };
    uint i = PLACES[vertex % 6];
    uint item = vertex / 6;
    Frame* frame = push.frame;
    if (push.source == 2) return drawTrail(frame, vertex);
    Particle particle = frame->particles[item];
    ParticleKind kind = frame->particleKinds[particle.look & 255];
    ParticleLook look = lookOf(particle, kind);
    float seed = look.seed;
    float3 away = particle.position - frame->eye;
    float ahead = dot(away, frame->forward);
    bool seen = particle.age < particle.life && ahead > NEAREST && kind.model == 0;
    bool mirrored = push.source != 0;
    if (mirrored) seen = seen && kind.glow > 0.0 && particle.position.y > 0.05;
    float radius = look.radius;
    float pixel = ahead * pixelCone(frame, ahead, frame->size.y);
    float shown = max(radius, pixel * THINNEST);
    float cover = radius / max(shown, 1e-6);
    float3 along = float3(0.0);
    float tail = 0.0;
    if (kind.stretch > 0.0) {
        float3 view = frame->parallel != 0 ? frame->forward : away / max(length(away), 1e-4);
        float3 swept = particle.velocity * kind.stretch;
        swept -= view * dot(swept, view);
        tail = length(swept) * 0.5;
        if (tail > 1e-5) along = swept / (tail * 2.0);
    }
    float3 right = sideways(frame, particle.position);
    float3 side;
    if (tail > 1e-5) {
        side = normalize(cross(along, cross(frame->up, right)));
    } else {
        float turn = seed * 2.0 * PI + kind.spin * (isResting(particle) ? 0.0 : particle.age) * (seed - 0.5) * 2.0;
        along = frame->up * cos(turn) + right * sin(turn);
        side = right * cos(turn) - frame->up * sin(turn);
        cover *= cover;
    }
    if (kind.shape == SHAPE_CHIP) side *= 0.55 + 0.45 * abs(sin(seed * 40.0 + (isResting(particle) ? 0.0 : particle.age * kind.spin)));
    float strength = cover * look.strength * saturate((ahead - NEAREST) / (shown * 2.0 + 0.02));
    float3 center = particle.position - along * tail;
    float distance = seenFrom(frame, frame->eye, particle.position);
    float spread = 0.0;
    float3 real = particle.position;
    if (mirrored) {
        center = float3(real.x, -real.y, real.z);
        spread = min(real.y * 0.35, length(away) * 0.08) + tail;
        tail = 0.0;
        side = right;
        along = frame->up;
    }
    float2 place = float2(float(i & 1), float(i >> 1)) * 2.0 - 1.0;
    float3 world = center + side * (place.x * (shown + spread * 0.5)) + along * (place.y * (tail + shown + spread * 2.0));
    float4 clip = projectClip(frame, world);
    float2 shift = frame->jitter * -2.0 / float2(frame->size);
    Corner corner;
    corner.position = seen ? float4(clip.x + shift.x * clip.w, -clip.y + shift.y * clip.w, clip.w * 0.5, clip.w) : float4(0.0, 0.0, 0.0, 1.0);
    corner.place = place;
    corner.color = look.tint * (kind.glow + unpackLight(particle.light) * kind.opacity) * strength;
    corner.opacity = kind.opacity * strength;
    corner.distance = distance;
    corner.depth = max(shown, 0.02);
    corner.shape = kind.shape;
    corner.life = float2(seed, look.share);
    corner.center = real;
    corner.size = shown;
    return corner;
}
