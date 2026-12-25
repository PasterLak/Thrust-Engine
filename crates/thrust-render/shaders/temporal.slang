#include "common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    float4 current = images[frame->light][id.xy];
    if (distance >= FAR) {
        images[frame->filterA][id.xy] = current;
        images[frame->moments][id.xy] = float4(0.0);
        return;
    }
    if (isShared(frame, id.xy)) {
        images[frame->filterA][id.xy] = current;
        return;
    }
    float2 uv = (float2(id.xy) + 0.5 + frame->jitter) / float2(frame->size);
    float2 previousUv = uv + images[frame->motion][id.xy].rg;
    float3 position = worldPosition(frame, id.xy, distance);
    float expected = seenFrom(frame, frame->previousEye, position);
    float3 normal = decodeOct(images[frame->normals][id.xy].zw);

    float4 history = float4(0.0);
    float3 moments = float3(0.0);
    float weightSum = 0.0;
    if (frame->reset == 0 && all(previousUv > 0.0) && all(previousUv < 1.0)) {
        float2 texel = previousUv * float2(frame->previousSize) - 0.5;
        int2 base = int2(floor(texel));
        float2 f = texel - floor(texel);
        float view = abs(dot(normal, frame->parallel != 0 ? frame->forward : normalize(position - frame->previousEye)));
        float tolerance = expected * (0.012 + 0.006 / max(view, 0.05)) + 0.02;
        for (int i = 0; i < 4; i++) {
            int2 offset = int2(i & 1, i >> 1);
            int2 pixel = base + offset;
            if (any(pixel < 0) || any(pixel >= int2(frame->previousSize))) continue;
            float stored = images[frame->previousDepth][pixel].r;
            if (abs(stored - expected) > tolerance) continue;
            float3 other = decodeOct(images[frame->previousNormals][pixel].zw);
            if (dot(other, normal) < 0.7) continue;
            float weight = (offset.x == 1 ? f.x : 1.0 - f.x) * (offset.y == 1 ? f.y : 1.0 - f.y) + 1e-4;
            history += images[frame->lightHistory][pixel] * weight;
            moments += images[frame->previousMoments][pixel].xyz * weight;
            weightSum += weight;
        }
    }
    float value = luminance(current.rgb);
    float count = 0.0;
    if (weightSum > 0.01) {
        history /= weightSum;
        moments /= weightSum;
        count = moments.z;
    }
    count = min(count + 1.0, INTERIOR ? frame->interior.memory : 32.0);
    float blend = 1.0 / count;
    float shadowBlend = max(blend, 0.14);
    float3 color = lerp(history.rgb, current.rgb, blend);
    float shadow = lerp(history.a, current.a, shadowBlend);
    float2 m = lerp(moments.xy, float2(value, value * value), blend);
    float variance = max(m.y - m.x * m.x, 0.0);
    if (count < 4.0) variance = max(variance, m.x * m.x * 2.0 / count);
    images[frame->filterA][id.xy] = float4(color, shadow);
    images[frame->moments][id.xy] = float4(m, count, variance);
}
