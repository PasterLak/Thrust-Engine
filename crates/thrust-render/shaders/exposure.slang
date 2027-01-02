#include "common.slang"

static const float VACUUM_EXPOSURE = 0.24;

float averageLight(Frame* frame) {
    float sum = 0.0;
    float weight = 0.0;
    for (int y = 0; y < 24; y++) {
        for (int x = 0; x < 40; x++) {
            float2 uv = (float2(x, y) + 0.5) / float2(40.0, 24.0);
            float3 color = textures[frame->resolved].SampleLevel(samplers[1], uv, 4.0).rgb;
            float w = 1.0 - 0.6 * length(uv - float2(0.5, 0.6));
            sum += log2(max(luminance(color), 1e-5)) * w;
            weight += w;
        }
    }
    return exp2(sum / weight);
}

float adapted(Frame* frame) {
    static const float COMFORT = 0.0022;
    float2 range = frame->interior.adaptation;
    if (range.y <= range.x) return 1.0;
    float seen = averageLight(frame) * max(frame->studioExposure, 1e-4);
    float target = clamp(pow(COMFORT / max(seen, 1e-5), 0.3), range.x, range.y);
    float before = frame->exposure[2];
    if (frame->reset != 0 || !(before > 0.0)) return target;
    float rate = target > before ? 0.45 : 2.2;
    return lerp(before, target, 1.0 - exp(-frame->delta * rate));
}

float measured(Frame* frame) {
    if (INTERIOR) {
        frame->exposure[2] = adapted(frame);
        return frame->studioExposure * frame->exposure[2];
    }
    float average = averageLight(frame);
    float target = clamp(0.4 * (1.0 + (0.7 + 0.8 * frame->rain) * frame->night) * pow(average, -0.72), 0.12, 20.0);
    if (frame->globeCount > 0) target = pow(target, frame->air) * pow(VACUUM_EXPOSURE, 1.0 - frame->air);
    bool fixed = STUDIO || frame->studioExposure > 0.0;
    if (fixed) target = frame->studioExposure;
    float current = fixed ? target : frame->exposure[0];
    float rate = frame->reset != 0 ? 1.0 : 1.0 - exp(-frame->delta * 2.5);
    return lerp(current, target, rate);
}

[shader("compute")]
[numthreads(1, 1, 1)]
void main() {
    Frame* frame = push.frame;
    frame->exposure[0] = frame->sharedExposure != nullptr ? frame->sharedExposure[0] : measured(frame);

    float limit = frame->reset != 0 ? 1.0 : 1.0 - exp(-frame->delta * 14.0);
    for (uint i = 0; i <= min(frame->lightCount, 64u); i++) {
        float3 toward = i == 0 ? frame->lightDirection * 10000.0 : frame->lights[i - 1].position - frame->eye;
        float range = length(toward);
        float ahead = dot(toward, frame->forward);
        float2 uv = float2(-1.0);
        float seen = 0.0;
        if (ahead > 0.0 && frame->parallel == 0) {
            float3 aside = toward - frame->axis * ahead;
            uv = float2(dot(aside, frame->right) / (ahead * frame->tanX) * 0.5 + 0.5, 0.5 - dot(aside, frame->up) / (ahead * frame->tanY) * 0.5);
            if (frame->bend.x > 0.0) uv = screenPlace(projectClip(frame, frame->eye + toward));
            for (int tap = 0; tap < 16; tap++) {
                float turn = float(tap) * 2.4;
                float2 spot = uv + float2(cos(turn), sin(turn) * 1.78) * 0.0018 * sqrt(float(tap));
                if (any(spot <= 0.0) || any(spot >= 1.0)) continue;
                seen += images[frame->depth][uint2(spot * float2(frame->size))].r > min(range - 0.5, 9000.0) ? 1.0 / 16.0 : 0.0;
            }
        }
        if (i > 0) seen *= (INTERIOR ? 1.0 : float(frame->lights[i - 1].flags & 1)) * frame->night * saturate(3.0 / max(range, 1.0));
        float* slot = frame->exposure + 4 + i * 4;
        slot[0] = uv.x;
        slot[1] = uv.y;
        slot[2] = lerp(slot[2], seen, limit);
        slot[3] = range;
    }
}
