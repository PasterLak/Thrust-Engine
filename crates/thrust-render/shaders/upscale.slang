#include "common.slang"

float3 toWorking(float3 color, float exposure) {
    color *= exposure;
    return color / (1.0 + max(color.r, max(color.g, color.b)));
}

float3 fromWorking(float3 color, float exposure) {
    color = saturate(color);
    return color / max(1.0 - max(color.r, max(color.g, color.b)), 0.002) / exposure;
}

float3 toYcocg(float3 c) {
    return float3(dot(c, float3(0.25, 0.5, 0.25)), dot(c, float3(0.5, 0.0, -0.5)), dot(c, float3(-0.25, 0.5, -0.25)));
}

float3 fromYcocg(float3 c) {
    return float3(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

float4 sampleHistory(Frame* frame, float2 uv) {
    float2 size = float2(frame->outputSize);
    float2 position = uv * size;
    float2 center = floor(position - 0.5) + 0.5;
    float2 f = position - center;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 p0 = (center - 1.0) / size;
    float2 p3 = (center + 2.0) / size;
    float2 p12 = (center + w2 / w12) / size;
    Texture2D<float4> history = textures[frame->previousResolved];
    float4 sum = history.SampleLevel(samplers[1], float2(p12.x, p0.y), 0.0) * (w12.x * w0.y);
    sum += history.SampleLevel(samplers[1], float2(p0.x, p12.y), 0.0) * (w0.x * w12.y);
    sum += history.SampleLevel(samplers[1], p12, 0.0) * (w12.x * w12.y);
    sum += history.SampleLevel(samplers[1], float2(p3.x, p12.y), 0.0) * (w3.x * w12.y);
    sum += history.SampleLevel(samplers[1], float2(p12.x, p3.y), 0.0) * (w12.x * w3.y);
    float total = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    return max(sum / total, 0.0);
}

bool leftBehind(Frame* frame, float2 uv) {
    int2 center = int2(uv * float2(frame->previousSize));
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 pixel = clamp(center + int2(x, y), int2(0), int2(frame->previousSize) - 1);
            if (isMoving(textures[frame->previousDepth][pixel].r)) return true;
        }
    }
    return false;
}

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
    float2 motion = images[frame->motion][closestPixel].rg;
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
        if (!moving && leftBehind(frame, previousUv)) {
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
