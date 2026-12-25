#include "gather_cells.slang"

static const float CENTER_SHARE = 0.25;
static const float SIDE_SHARE = 0.1875;

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    int2 cells = int2(frame->size + 1) / 2;
    int2 cell = int2(id.xy);
    if (any(cell >= cells)) return;
    float4 center = images[push.source][cell];
    int2 pixel = gatherPixel(frame, cell);
    float distance = images[frame->depth][pixel].r;
    if (distance >= FAR) {
        images[push.target][cell] = center;
        return;
    }
    float4 normals = images[frame->normals][pixel];
    float3 shading = decodeOct(normals.xy);
    float3 normal = decodeOct(normals.zw);
    float3 position = worldPosition(frame, uint2(pixel), distance);
    float planeScale = 1.0 / (distance * 0.008 * float(push.stepSize) + 0.01);
    bool slanted = push.filterShadow != 0;
    float3 sum = center.rgb * CENTER_SHARE;
    float weightSum = CENTER_SHARE;
    for (int i = 0; i < 4; i++) {
        int side = (i & 1) * 2 - 1;
        int2 offset = slanted ? int2(side, (i >> 1) * 2 - 1) : i < 2 ? int2(side, 0) : int2(0, side);
        int2 other = cell + offset * int(push.stepSize);
        if (any(other < 0) || any(other >= cells)) continue;
        int2 source = gatherPixel(frame, other);
        float reach = images[frame->depth][source].r;
        if (reach >= FAR) continue;
        float gap = abs(dot(worldPosition(frame, uint2(source), reach) - position, normal));
        float alike = saturate(dot(shading, decodeOct(images[frame->normals][source].xy)));
        alike *= alike;
        alike *= alike;
        alike *= alike;
        float weight = SIDE_SHARE * alike * alike * alike * exp(-gap * planeScale);
        sum += images[push.source][other].rgb * weight;
        weightSum += weight;
    }
    images[push.target][cell] = float4(sum / weightSum, center.a);
}
