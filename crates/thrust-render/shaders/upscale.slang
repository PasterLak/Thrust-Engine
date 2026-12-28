#include "history.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->outputSize)) return;
    float exposure = frame->exposure[0];
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->outputSize);
    if (isHidden(frame, uv)) {
        images[frame->resolved][id.xy] = float4(0.0);
        return;
    }
    float2 position = uv * float2(frame->size) - frame->jitter;
    int2 center = int2(floor(position));
    float ratio = float(frame->outputSize.x) / float(frame->size.x);

    float3 sum = float3(0.0);
    float weightSum = 0.0;
    float nearestWeight = 0.0;
    float3 mean = float3(0.0);
    float3 squares = float3(0.0);
    float steady = 1.0;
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
        }
    }
    float3 current = sum / max(weightSum, 1e-5);
    mean /= 9.0;
    float3 deviation = sqrt(max(squares / 9.0 - mean * mean, 0.0));
    float4 near = images[push.source][clamp(center, int2(0), int2(frame->size) - 1)];
    float2 motion = near.xy;
    float2 previousUv = uv + motion;
    float3 result = weightSum > 1e-4 ? current : mean;
    float samples = 1.0;
    if (frame->reset == 0 && all(previousUv > 0.0) && all(previousUv < 1.0)) {
        bool aside = isAside(frame, uv);
        float4 stored = aside ? textures[frame->previousResolved].SampleLevel(samplers[1], previousUv, 0.0) : sampleHistory(frame, previousUv);
        float3 history = toYcocg(toWorking(stored.rgb, exposure));
        float speed = length(motion * float2(frame->outputSize));
        float width = lerp(1.7, 1.0, saturate(speed * 0.1));
        float3 clipped = clamp(history, mean - deviation * width, mean + deviation * width);
        float rejected = saturate(length(history - clipped) * 6.0);
        if (near.z > 0.0) {
            stored.a = 0.0;
            clipped = current;
        }
        samples = min(stored.a * (1.0 - rejected * 0.6) + nearestWeight, 14.0 * steady);
        float blend = clamp(nearestWeight / max(samples, 1e-3), 0.02, 1.0);
        result = lerp(clipped, current, blend);
    }
    float3 linear = fromWorking(fromYcocg(result), exposure);
    images[frame->resolved][id.xy] = float4(linear, samples);
}
