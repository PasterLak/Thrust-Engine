#ifndef THRUST_LAMPS
#define THRUST_LAMPS
#include "scene.slang"

float3 sampleLamps(Frame* frame, float3 position, float3 normal, bool foliage, float3 origin, inout Random random) {
    if (frame->night <= 0.0 || frame->lightCount == 0) return float3(0.0);
    float total = 0.0;
    float chosenWeight = 0.0;
    float3 chosen = float3(0.0);
    float3 chosenDirection = float3(0.0);
    float chosenDistance = 0.0;
    for (uint i = 0; i < frame->lightCount; i++) {
        float3 direction;
        float distance;
        float3 value = lampIrradiance(frame, i, position, normal, foliage, direction, distance);
        float weight = luminance(value);
        if (weight <= 0.0) continue;
        total += weight;
        if (random.next() * total < weight) {
            chosen = value;
            chosenWeight = weight;
            chosenDirection = direction;
            chosenDistance = distance;
        }
    }
    if (chosenWeight <= 1e-6) return float3(0.0);
    float3 aim = coneDirection(chosenDirection, 0.08 / chosenDistance, random.next2());
    float visible = traceVisibility(frame, origin, aim, max(chosenDistance - 0.35, 0.0));
    return chosen * (visible * total / chosenWeight);
}

#endif
