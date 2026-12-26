#include "sheet_draw.slang"

[shader("vertex")]
MarkCorner main(uint vertex: SV_VulkanVertexID) {
    static const uint PLACES[6] = { 0, 1, 2, 2, 1, 3 };
    uint i = PLACES[vertex % 6];
    uint item = vertex / 6;
    item += 1;
    Mark mark = sheetMarks()[item];
    float2 size = float2(push.filterShadow & 0xffff, push.filterShadow >> 16);
    float2 reach = mark.half + 1.0 + (mark.kind == TEXT ? mark.border : 0.0);
    float2 across = abs(mark.axis) * reach.x + abs(mark.axis.yx) * reach.y;
    float4 clip = float4(unpackSides(mark.clip));
    bool seen = all(mark.center + across > clip.xy) && all(mark.center - across < min(clip.zw, size));
    float2 local = float2((i & 1) != 0 ? reach.x : -reach.x, (i >> 1) != 0 ? reach.y : -reach.y);
    float2 place = mark.center + mark.axis * local.x + float2(-mark.axis.y, mark.axis.x) * local.y;
    MarkCorner corner;
    corner.position = seen ? float4(place / size * 2.0 - 1.0, 0.5, 1.0) : float4(0.0, 0.0, 0.0, 1.0);
    corner.local = local;
    corner.item = item;
    return corner;
}
