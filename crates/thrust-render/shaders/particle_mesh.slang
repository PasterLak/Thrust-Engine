#include "particle_draw.slang"

static const float NEAREST = 0.08;
static const float THINNEST = 0.6;

float3 unpackShine(uint packed) {
    float scale = exp2(float(int(packed >> 27) - 24));
    return float3(float(packed & 511), float((packed >> 9) & 511), float((packed >> 18) & 511)) * scale;
}

[shader("mesh")]
[numthreads(64, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<Corner, 256> corners,
          OutputIndices<uint3, 128> triangles) {
    Frame* frame = push.frame;
    uint first = (group.y * 256 + group.x) * PER_GROUP;
    uint count = first < frame->particleCount ? min(frame->particleCount - first, PER_GROUP) : 0;
    SetMeshOutputCounts(max(count * 4, FEWEST_TRIANGLES * 3), max(count * 2, FEWEST_TRIANGLES));
    if (count == 0 && thread < FEWEST_TRIANGLES) {
        Corner nothing = {};
        for (uint i = 0; i < 3; i++) corners[i] = nothing;
        triangles[0] = uint3(0, 1, 2);
    }
    if (thread >= count) return;
    Particle particle = frame->particles[first + thread];
    ParticleKind kind = frame->particleKinds[particle.look & 255];
    float seed = float(particle.look >> 8) / 16777215.0;
    float3 away = particle.position - frame->eye;
    float ahead = dot(away, frame->forward);
    bool seen = particle.age < particle.life && ahead > NEAREST;
    bool mirrored = push.source != 0;
    if (mirrored) seen = seen && kind.glow > 0.0 && particle.position.y > 0.05;
    float share = saturate(particle.age / particle.life);
    float radius = lerp(kind.size, kind.lastSize, share) * (0.7 + 0.6 * seed) * 0.5;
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
    float3 side;
    if (tail > 1e-5) {
        side = normalize(cross(along, frame->forward));
    } else {
        float turn = seed * 2.0 * PI + kind.spin * (particle.resting != 0 ? 0.0 : particle.age) * (seed - 0.5) * 2.0;
        along = frame->up * cos(turn) + frame->right * sin(turn);
        side = frame->right * cos(turn) - frame->up * sin(turn);
        cover *= cover;
    }
    if (kind.shape == SHAPE_CHIP) side *= 0.55 + 0.45 * abs(sin(seed * 40.0 + (particle.resting != 0 ? 0.0 : particle.age * kind.spin)));
    float strength = cover * saturate((1.0 - share) / kind.fade) * saturate((ahead - NEAREST) / (shown * 2.0 + 0.02));
    float3 tint = lerp(kind.color, kind.lastColor, share);
    float3 center = particle.position - along * tail;
    float distance = seenFrom(frame, frame->eye, particle.position);
    float spread = 0.0;
    float3 real = particle.position;
    if (mirrored) {
        center = float3(real.x, -real.y, real.z);
        spread = min(real.y * 0.35, length(away) * 0.08) + tail;
        tail = 0.0;
        side = frame->right;
        along = frame->up;
    }
    for (uint i = 0; i < 4; i++) {
        float2 place = float2(float(i & 1), float(i >> 1)) * 2.0 - 1.0;
        float3 world = center + side * (place.x * (shown + spread * 0.5)) + along * (place.y * (tail + shown + spread * 2.0));
        float4 clip = transform(frame->viewProjection, world);
        float2 shift = frame->jitter * -2.0 / float2(frame->size);
        Corner corner;
        corner.position = screenUp(seen ? float4(clip.x + shift.x * clip.w, -clip.y + shift.y * clip.w, clip.w * 0.5, clip.w) : float4(0.0, 0.0, 0.0, 1.0));
        corner.place = place;
        corner.color = tint * (kind.glow + unpackShine(particle.light) * kind.opacity) * strength;
        corner.opacity = kind.opacity * strength;
        corner.distance = distance;
        corner.depth = max(shown, 0.02);
        corner.shape = kind.shape;
        corner.center = real;
        corner.size = shown;
        corners[thread * 4 + i] = corner;
    }
    uint base = thread * 4;
    triangles[thread * 2] = uint3(base, base + 1, base + 2);
    triangles[thread * 2 + 1] = uint3(base + 2, base + 1, base + 3);
}
