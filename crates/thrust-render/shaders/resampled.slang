#ifndef THRUST_RESAMPLED
#define THRUST_RESAMPLED
#include "resample.slang"

bool shines(Frame* frame, uint lamp) {
    return !INTERIOR && (frame->lights[lamp].flags & LAMP_SHINING) != 0;
}

void resampledLight(Frame* frame, uint2 pixel, float distance, float3 position, float3 origin, float3 normal, float3 shading, bool foliage, Bounce fresh, float total, uint rays, inout Random random, out float3 indirect, out float3 lamps) {
    float3 lit = INTERIOR ? normal : shading;
    Chosen chosen = {};
    float lampTotal = 0.0;
    chosen.bounceKnown = true;
    chosen.bounce = fresh;
    chosen.target = bounceTarget(position, shading, fresh);
    chosen.count = float(rays);

    chosen.lamp = 0xffffffff;
    chosen.lampKnown = true;
    float3 toward;
    float span;
    if (lampsLit(frame)) {
        uint node = 0;
        for (uint i = nextLamp(frame, position, node); i != NO_LAMP; i = nextLamp(frame, position, node)) {
            if (isBeam(frame, i)) continue;
            float weight = luminance(lampIrradiance(frame, i, position, lit, foliage, toward, span));
            if (weight <= 0.0) continue;
            lampTotal += weight;
            if (random.next() * lampTotal < weight) {
                chosen.lamp = i;
                chosen.lampTarget = weight;
            }
        }
        chosen.lampCount = 1.0;
        if (lampTotal > 1e-6) {
            if (shines(frame, chosen.lamp)) {
                chosen.lampKnown = false;
            } else {
                lampSample(frame, chosen.lamp, position, origin, lit, foliage, random, toward, span);
                lampTotal *= traceVisibility(frame, INTERIOR && foliage ? throughCloth(position, toward) : origin, toward, max(span, 0.0));
            }
        }
    }

    reuse(frame, pixel, distance, position, normal, shading, lit, foliage, random, chosen, total, lampTotal);

    chosen.weight = chosen.target > 1e-7 ? total / (chosen.count * chosen.target) : 0.0;
    float3 away = chosen.bounce.sky ? chosen.bounce.position : chosen.bounce.position - position;
    float reach = chosen.bounce.sky ? 150.0 : length(away);
    away /= chosen.bounce.sky ? 1.0 : max(reach, 1e-4);
    chosen.lampWeight = chosen.lampTarget > 1e-7 ? lampTotal / (chosen.lampCount * chosen.lampTarget) : 0.0;
    frame->reservoirs[pixel.y * frame->size.x + pixel.x] = pack(chosen, position);
    if (!chosen.bounceKnown && chosen.weight > 0.0) {
        chosen.weight *= dot(away, normal) > 0.0 ? traceVisibility(frame, origin, away, reach * 0.985 - 0.01) : 0.0;
    }
    indirect = chosen.bounce.radiance * (saturate(dot(shading, away)) / PI * chosen.weight);

    lamps = float3(0.0);
    if (chosen.lampWeight > 0.0) {
        float3 value = lampSample(frame, chosen.lamp, position, origin, lit, foliage, random, toward, span);
        if (!chosen.lampKnown || shines(frame, chosen.lamp)) value *= traceVisibility(frame, INTERIOR && foliage ? throughCloth(position, toward) : origin, toward, max(span, 0.0));
        lamps = value * (chosen.lampWeight * particleShade(frame, origin, toward, max(span, 0.0)));
    }
}

#endif
