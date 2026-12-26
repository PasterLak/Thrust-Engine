#include "resample.slang"
#include "particle_look.slang"

static const float GRAVITY = 9.81;

#ifdef THRUST_NO_RAYS
bool meets(Frame* frame, float3 from, float3 stride, out float travelled, out float3 normal) {
    static const float THICKEST = 0.4;
    travelled = 0.0;
    normal = float3(0.0);
    float3 position = from + stride;
    float4 clip = transform(frame->viewProjection, position);
    if (clip.w <= 0.0) return false;
    float2 uv = float2(clip.x, -clip.y) / clip.w * 0.5 + 0.5;
    if (any(uv < 0.0) || any(uv >= 1.0)) return false;
    uint2 pixel = uint2(uv * float2(frame->size));
    float seen = images[frame->depth][pixel].r;
    float behind = length(position - frame->eye) - seen;
    if (behind < 0.0 || behind > THICKEST || length(from - frame->eye) > seen + 0.05) return false;
    normal = decodeOct(images[frame->normals][pixel].zw);
    return true;
}

float sunOn(Frame* frame, float3 position) {
    return sunMap(frame, position, frame->lightDirection);
}
#else
bool meets(Frame* frame, float3 from, float3 stride, out float travelled, out float3 normal) {
    normal = float3(0.0);
    travelled = 0.0;
    float reach = length(stride);
    static const uint MODEL = 9;
    static const int MOST_SKIPPED = 4;
    float3 direction = stride / reach;
    float skipped = 0.0;
    Hit hit = {};
    for (int i = 0; i < MOST_SKIPPED; i++) {
        hit = traceClosest(frame, from + direction * skipped, direction, reach + 0.002 - skipped, MASK_CASTERS, 0.002);
        if (!hit.valid || frame->instances[hit.instance].kind != MODEL) break;
        skipped += hit.distance + 0.0005;
        hit.valid = false;
        if (skipped >= reach) break;
    }
    if (!hit.valid) return false;
    Triangle triangle = Triangle(frame->geometries[hit.geometry], hit.primitive);
    float3 edge = mul(hit.toWorld, float4(triangle.b.position - triangle.a.position, 0.0));
    float3 other = mul(hit.toWorld, float4(triangle.c.position - triangle.a.position, 0.0));
    normal = normalize(cross(edge, other));
    travelled = hit.distance + skipped;
    return true;
}

float sunOn(Frame* frame, float3 position) {
    return traceVisibility(frame, position, frame->lightDirection, 300.0);
}
#endif

float3 lightOn(Frame* frame, float3 position, inout Random random) {
    float3 up = float3(0.0, 1.0, 0.0);
    float3 aim = cosineDirection(up, random.next2());
    float3 light = skyRadiance(frame, aim, 5.0) * traceVisibility(frame, position, aim, 150.0);
    light += frame->lightColor * (0.5 * sunOn(frame, position));
    return light + sampleLamps(frame, position, up, true, position, random);
}

void leaveTrail(Frame* frame, uint index, Particle particle, ParticleKind kind, float before, float3 from) {
    ParticleHead* head = frame->particleHead;
    if (head == nullptr || kind.trail <= 0.0) return;
    uint trail = trailOf(particle);
    if (trail >= head->trailCount || head->trailOwners[trail] != index + 1) return;
    uint now = uint(trailClock(kind, particle.age));
    uint earlier = uint(trailClock(kind, before));
    for (uint i = max(earlier + 1, max(now, 7u) - 7); i <= now; i++) head->trails[trail].points[i % TRAIL_POINTS] = from;
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (id.x >= frame->particleCount) return;
    Particle particle = frame->particles[id.x];
    if (particle.age >= particle.life) return;
    ParticleKind kind = frame->particleKinds[particle.look & 255];
    Random random = Random(uint2(id.x & 8191, id.x >> 13), frame->index, 7);
    float delta = min(frame->delta, 0.1);
    bool fresh = particle.age == 0.0;
    float before = particle.age;
    float3 from = particle.position;
    bool model = kind.model != 0;
    float body = model ? kind.body * lookOf(particle, kind).radius * 1.2 : 0.0;
    amongParticles = true;
    particle.age += delta;
    if (model && !isResting(particle)) particle.light = asuint(particle.age);
    if (!isResting(particle)) {
        float3 wind = float3(frame->windHeading.x, 0.0, frame->windHeading.y) * (frame->wind * 6.0 * kind.wind);
        particle.velocity.y -= GRAVITY * kind.gravity * delta;
        particle.velocity = wind + (particle.velocity - wind) * exp(-(kind.drag + kind.wind) * delta);
        float3 stride = particle.velocity * delta;
        float reach = length(stride);
        if (kind.impact > -1.5 && reach > 1e-6) {
            float travelled;
            float3 normal;
            if (meets(frame, particle.position, stride * ((reach + body) / reach), travelled, normal)) {
                if (dot(normal, stride) > 0.0) normal = -normal;
                particle.position += stride / reach * max(travelled - body, 0.0) + normal * 0.004;
                stride = float3(0.0);
                if (kind.impact < 0.0) {
                    particle.age = particle.life;
                } else {
                    float into = dot(particle.velocity, normal);
                    float3 along = particle.velocity - normal * into;
                    particle.velocity = (along * 0.7 - normal * into) * kind.impact;
                    if (kind.impact == 0.0 || length(particle.velocity) < 0.25) {
                        particle.velocity = float3(0.0);
                        particle.resting |= 1;
                    }
                }
            }
        }
        particle.position += stride;
    }
    leaveTrail(frame, id.x, particle, kind, before, from);
    if (!model && kind.opacity > 0.0 && (fresh || ((id.x + frame->index) & 3) == 0)) {
        float3 light = lightOn(frame, particle.position, random);
        if (any(isnan(light)) || any(isinf(light))) light = float3(0.0);
        particle.light = packLight(fresh ? light : lerp(unpackLight(particle.light), light, 0.2));
    }
    frame->particles[id.x] = particle;
}
