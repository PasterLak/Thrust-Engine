#include "resample.slang"

static const float GRAVITY = 9.81;

float3 lightOn(Frame* frame, float3 position, inout Random random) {
    float3 up = float3(0.0, 1.0, 0.0);
    float3 aim = cosineDirection(up, random.next2());
    float3 light = skyRadiance(frame, aim, 5.0) * traceVisibility(frame, position, aim, 150.0);
    float sun = traceVisibility(frame, position, frame->lightDirection, 300.0);
    light += frame->lightColor * (0.5 * sun);
    return light + sampleLamps(frame, position, up, true, position, random);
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
    particle.age += delta;
    if (particle.resting == 0) {
        float3 wind = float3(frame->windHeading.x, 0.0, frame->windHeading.y) * (frame->wind * 6.0 * kind.wind);
        particle.velocity.y -= GRAVITY * kind.gravity * delta;
        particle.velocity = wind + (particle.velocity - wind) * exp(-(kind.drag + kind.wind) * delta);
        float3 stride = particle.velocity * delta;
        float reach = length(stride);
        if (kind.impact > -1.5 && reach > 1e-6) {
            Hit hit = traceClosest(frame, particle.position, stride / reach, reach + 0.002, MASK_CASTERS, 0.002);
            if (hit.valid) {
                Triangle triangle = Triangle(frame->geometries[hit.geometry], hit.primitive);
                float3 edge = mul(hit.toWorld, float4(triangle.b.position - triangle.a.position, 0.0));
                float3 other = mul(hit.toWorld, float4(triangle.c.position - triangle.a.position, 0.0));
                float3 normal = normalize(cross(edge, other));
                if (dot(normal, stride) > 0.0) normal = -normal;
                particle.position += stride / reach * hit.distance + normal * 0.004;
                stride = float3(0.0);
                if (kind.impact < 0.0) {
                    particle.age = particle.life;
                } else {
                    float into = dot(particle.velocity, normal);
                    float3 along = particle.velocity - normal * into;
                    particle.velocity = (along * 0.7 - normal * into) * kind.impact;
                    if (kind.impact == 0.0 || length(particle.velocity) < 0.25) {
                        particle.velocity = float3(0.0);
                        particle.resting = 1;
                    }
                }
            }
        }
        particle.position += stride;
    }
    if (kind.opacity > 0.0 && (fresh || ((id.x + frame->index) & 3) == 0)) {
        float3 light = lightOn(frame, particle.position, random);
        if (any(isnan(light)) || any(isinf(light))) light = float3(0.0);
        particle.light = packLight(fresh ? light : lerp(unpackLight(particle.light), light, 0.2));
    }
    frame->particles[id.x] = particle;
}
