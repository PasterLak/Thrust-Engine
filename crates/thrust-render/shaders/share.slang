#include "foveation.slang"

static const float ENOUGH = 0.4;

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    Frame* first = frame->firstEye;
    if (any(id.xy >= frame->size)) return;
    images[frame->moments][id.xy] = float4(0.0);
    float distance = images[frame->depth][id.xy].r;
    if (distance >= FAR) return;
    float3 position = worldPosition(frame, id.xy, distance);
    float4 clip = transform(first->viewProjection, position);
    if (clip.w <= 0.0) return;
    float2 size = float2(first->size);
    float2 place = (clip.xy / clip.w * float2(0.5, -0.5) + 0.5) * size - 0.5 - first->jitter;
    if (any(place < 0.0) || any(place >= size - 1.0)) return;
    float3 normal = decodeOct(images[frame->normals][id.xy].zw);
    float3 shading = decodeOct(images[frame->normals][id.xy].xy);
    float expected = length(position - first->eye);
    float slope = max(abs(dot(normal, position - first->eye)) / expected, 0.05);
    float tolerance = expected * (0.002 + 0.002 / slope) + 0.002;
    int2 corner = int2(place);
    float2 part = place - float2(corner);
    float4 sum = float4(0.0);
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 offset = int2(i & 1, i >> 1);
        int2 pixel = corner + offset;
        if (abs(images[first->depth][pixel].r - expected) > tolerance) continue;
        float4 normals = images[first->normals][pixel];
        if (dot(decodeOct(normals.zw), normal) < 0.9 || dot(decodeOct(normals.xy), shading) < 0.9) continue;
        float2 near = select(offset == 1, part, 1.0 - part);
        float weight = near.x * near.y;
        sum += images[push.source][pixel] * weight;
        total += weight;
    }
    if (total < ENOUGH) return;
    float4 light = sum / total;
    float level = luminance(light.rgb);
    images[frame->light][id.xy] = light;
    images[frame->moments][id.xy] = float4(level, level * level, SHARED_COUNT, 0.0);
}
