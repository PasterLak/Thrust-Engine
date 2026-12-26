#include "common.slang"

static const int REACH = 4;
static const int BORDER = REACH + 1;
static const int SIDE = 8 + BORDER * 2;

groupshared float4 means[SIDE * SIDE];

float4 estimate(Frame* frame, int2 pixel) {
    pixel = clamp(pixel, int2(0), int2(frame->outputSize) - 1);
    float4 sum = frame->accumulated[uint(pixel.y) * frame->outputSize.x + uint(pixel.x)];
    float count = float(max(frame->samples, 1u));
    float3 mean = sum.rgb / count;
    float bright = luminance(mean);
    float spread = max(sum.w / count - bright * bright, 0.0) / max(count - 1.0, 1.0);
    return float4(mean, spread);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID, uint3 group: SV_GroupID, uint3 inner: SV_GroupThreadID, uint slot: SV_GroupIndex) {
    Frame* frame = push.frame;
    int2 corner = int2(group.xy) * 8 - BORDER;
    for (uint i = slot; i < SIDE * SIDE; i += 64) means[i] = estimate(frame, corner + int2(i % SIDE, i / SIDE));
    GroupMemoryBarrierWithGroupSync();
    if (any(id.xy >= frame->outputSize)) return;

    if (frame->paths.denoise <= 0.0) {
        images[frame->resolved][id.xy] = float4(estimate(frame, int2(id.xy)).rgb, 1.0);
        return;
    }
    int center = (int(inner.y) + BORDER) * SIDE + int(inner.x) + BORDER;
    float own[9];
    float doubt[9];
    for (int i = 0; i < 9; i++) {
        float4 value = means[center + (i / 3 - 1) * SIDE + i % 3 - 1];
        own[i] = luminance(value.rgb);
        doubt[i] = value.w;
    }
    float3 sum = means[center].rgb;
    float weights = 1.0;
    float floor = 1e-10 + own[4] * own[4] * 1e-6;
    for (int y = -REACH; y <= REACH; y++) {
        for (int x = -REACH; x <= REACH; x++) {
            if (x == 0 && y == 0) continue;
            int there = center + y * SIDE + x;
            float apart = 0.0;
            for (int i = 0; i < 9; i++) {
                float4 value = means[there + (i / 3 - 1) * SIDE + i % 3 - 1];
                float gap = own[i] - luminance(value.rgb);
                apart += (gap * gap - doubt[i] - min(doubt[i], value.w)) / (floor + frame->paths.denoise * (doubt[i] + value.w));
            }
            float weight = exp(-max(apart / 9.0, 0.0));
            sum += means[there].rgb * weight;
            weights += weight;
        }
    }
    images[frame->resolved][id.xy] = float4(sum / weights, 1.0);
}
