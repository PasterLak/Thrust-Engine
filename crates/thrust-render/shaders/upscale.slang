#include "history.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->outputSize)) return;
    float exposure = frame->exposure[0];
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->outputSize);
    float2 position = uv * float2(frame->size) - frame->jitter;
    int2 center = int2(floor(position));
    float ratio = float(frame->outputSize.x) / float(frame->size.x);

    float3 sum = float3(0.0);
    float weightSum = 0.0;
    float nearestWeight = 0.0;
    float3 mean = float3(0.0);
    float3 squares = float3(0.0);
    float closest = 1e9;
    int2 closestPixel = center;
    float steady = 1.0;
    bool moving = false;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 pixel = clamp(center + int2(x, y), int2(0), int2(frame->size) - 1);
            float4 source = images[frame->hdr][pixel];
            steady = min(steady, source.a);
            float3 color = toYcocg(toWorking(source.rgb, exposure));
            float2 offset = (float2(center + int2(x, y)) + 0.5 - position) * ratio;
            float weight = exp(-0.85 * dot(offset, offset));
            sum += color * weight;
            weightSum += weight;
            nearestWeight = max(nearestWeight, weight);
            mean += color;
            squares += color * color;
            float depth = images[frame->depth][pixel].r;
            moving |= isMoving(depth);
            if (depth < closest) {
                closest = depth;
                closestPixel = pixel;
            }
        }
    }
    float3 current = sum / max(weightSum, 1e-5);
    mean /= 9.0;
    float3 deviation = sqrt(max(squares / 9.0 - mean * mean, 0.0));
    Nearby near;
    near.current = weightSum > 1e-4 ? current : mean;
    near.mean = mean;
    near.deviation = deviation;
    near.closest = closestPixel;
    near.weight = nearestWeight;
    near.steady = steady;
    near.moving = moving;
    images[frame->resolved][id.xy] = blendHistory(frame, uv, near);
}
