#include "common.slang"

static const float KERNEL[2] = { 0.5, 0.25 };

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    float distance = images[frame->depth][id.xy].r;
    float4 center = images[push.source][id.xy];
    if (distance >= FAR || isShared(frame, id.xy)) {
        images[push.target][id.xy] = center;
        return;
    }
    float4 normals = images[frame->normals][id.xy];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    float3 position = worldPosition(frame, id.xy, distance);
    float4 stats = images[frame->moments][id.xy];
    float stride = float(push.stepSize);
    float sigma = 3.0 * sqrt(stats.w / max(stats.z, 1.0) + 1e-8) + 0.25 * stats.x / sqrt(stats.z) + 1e-5;
    float value = luminance(center.rgb);
    float planeScale = 1.0 / (distance * 0.004 * stride + 0.01);
    float penumbra = center.a * (1.0 - center.a);
    float3 sum = center.rgb * KERNEL[0] * KERNEL[0];
    float weightSum = KERNEL[0] * KERNEL[0];
    float shadow = center.a * weightSum;
    float shadowSum = weightSum;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            if (x == 0 && y == 0) continue;
            int2 pixel = int2(id.xy) + int2(x, y) * int(push.stepSize);
            if (any(pixel < 0) || any(pixel >= int2(frame->size))) continue;
            float other = images[frame->depth][pixel].r;
            if (other >= FAR) continue;
            float3 offset = worldPosition(frame, uint2(pixel), other) - position;
            float weight = KERNEL[abs(x)] * KERNEL[abs(y)] * exp(-abs(dot(offset, normal)) * planeScale);
            float3 otherNormal = decodeOct(images[frame->normals][pixel].xy);
            weight *= pow(saturate(dot(shading, otherNormal)), 24.0);
            float4 texel = images[push.source][pixel];
            float colorWeight = weight * exp(-abs(luminance(texel.rgb) - value) / sigma);
            sum += texel.rgb * colorWeight;
            weightSum += colorWeight;
            float shadowWeight = weight * exp(-abs(texel.a - center.a) / (0.08 + penumbra * 3.0));
            shadow += texel.a * shadowWeight;
            shadowSum += shadowWeight;
        }
    }
    float filtered = push.filterShadow != 0 ? shadow / shadowSum : center.a;
    images[push.target][id.xy] = float4(sum / weightSum, filtered);
}
