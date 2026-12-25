#include "quad_common.slang"

[shader("vertex")]
Point main(uint corner: SV_VulkanVertexID, uint index: SV_VulkanInstanceID) {
    static const float2 PLACES[6] = { float2(0, 0), float2(1, 0), float2(1, 1), float2(1, 1), float2(0, 1), float2(0, 0) };
    Quad* quad = push.quads + index;
    float2 place = PLACES[corner];
    float2 pixel = quad->corner + quad->along * place.x + quad->down * place.y;
    Point point;
    point.position = float4(pixel / float2(push.size) * 2.0 - 1.0, 0.0, 1.0);
    point.place = place;
    point.index = index;
    return point;
}
