#include "common.slang"

static const float KERNEL[2] = { 0.5, 0.25 };
static const float LEAN_SHARE = 0.1875;

float power24(float x) {
    float squared = x * x;
    float fourth = squared * squared;
    float eighth = fourth * fourth;
    return eighth * eighth * eighth;
}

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
    float2 extent = float2(frame->size);
    float2 ndc = (float2(id.xy) + 0.5 + frame->jitter) / extent * 2.0 - 1.0;
    float2 across = float2(frame->tanX, frame->tanY);
    float2 slant = float2(ndc.x, -ndc.y) * across;
    float2 stepped = float2(2.0, -2.0) / extent * across * float(push.stepSize);
    float3 facing = float3(dot(frame->right, normal), dot(frame->up, normal), dot(frame->forward, normal));
    float ahead = bentAhead(frame, slant.x);
    float height = (dot(slant, facing.xy) + facing.z * ahead) * rsqrt(dot(slant, slant) + ahead * ahead) * distance;
    float4 stats = images[frame->moments][id.xy];
    float stride = float(push.stepSize);
    float sigma = 3.0 * sqrt(stats.w / max(stats.z, 1.0) + 1e-8) + 0.25 * stats.x / sqrt(stats.z) + 1e-5;
    float value = luminance(center.rgb);
    float colorScale = 1.0 / sigma;
    float planeScale = 1.0 / (distance * 0.004 * stride + 0.01);
    float penumbra = center.a * (1.0 - center.a);
    float shadowScale = 1.0 / (0.08 + penumbra * 3.0);
    float3 sum = center.rgb * KERNEL[0] * KERNEL[0];
    float weightSum = KERNEL[0] * KERNEL[0];
    float shadow = center.a * weightSum;
    float shadowSum = weightSum;
    bool lean = (frame->features & USE_LEAN) != 0;
    int skipped = countbits(push.stepSize - 1) & 1;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            if (x == 0 && y == 0) continue;
            if (lean && ((x + y) & 1) == skipped) continue;
            int2 pixel = int2(id.xy) + int2(x, y) * int(push.stepSize);
            if (any(pixel < 0) || any(pixel >= int2(frame->size))) continue;
            float other = images[frame->depth][pixel].r;
            if (other >= FAR) continue;
            float2 aside = slant + stepped * float2(x, y);
            float beside = bentAhead(frame, aside.x);
            float otherHeight = (dot(aside, facing.xy) + facing.z * beside) * rsqrt(dot(aside, aside) + beside * beside) * other;
            float gap = abs(otherHeight - height) * planeScale;
            float alike = power24(saturate(dot(shading, decodeOct(images[frame->normals][pixel].xy))));
            float weight = (lean ? LEAN_SHARE : KERNEL[abs(x)] * KERNEL[abs(y)]) * alike;
            float4 texel = images[push.source][pixel];
            float colorWeight = weight * exp(-gap - abs(luminance(texel.rgb) - value) * colorScale);
            sum += texel.rgb * colorWeight;
            weightSum += colorWeight;
            if (push.filterShadow == 0) continue;
            float shadowWeight = weight * exp(-gap - abs(texel.a - center.a) * shadowScale);
            shadow += texel.a * shadowWeight;
            shadowSum += shadowWeight;
        }
    }
    float filtered = push.filterShadow != 0 ? shadow / shadowSum : center.a;
    images[push.target][id.xy] = float4(sum / weightSum, filtered);
}
