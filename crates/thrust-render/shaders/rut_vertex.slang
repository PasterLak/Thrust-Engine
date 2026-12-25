#include "rut_common.slang"

[shader("vertex")]
Mark main(uint corner: SV_VulkanVertexID, uint index: SV_VulkanInstanceID) {
    static const float2 PLACES[6] = { float2(-1, -1), float2(1, -1), float2(1, 1), float2(1, 1), float2(-1, 1), float2(-1, -1) };
    Ruts* ruts = push.frame->ruts;
    float2 place = PLACES[corner];
    Mark mark;
    if (push.source == 1) {
        mark.position = float4(place, 0.0, 1.0);
        mark.local = place;
        mark.shape = float4(0.0);
        return mark;
    }
    Rut rut = ruts->list[index];
    float2 right = float2(rut.heading.y, -rut.heading.x);
    float pad = max(ruts->texel.x, ruts->texel.y);
    float2 extent = max(rut.half, float2(pad * 0.5)) + pad;
    float2 world = rut.place + right * (place.x * extent.x) + rut.heading * (place.y * extent.y);
    mark.position = float4((world - ruts->origin) * ruts->inverse * 2.0 - 1.0, 0.0, 1.0);
    mark.local = place * extent;
    mark.shape = float4(rut.half, rut.kind, rut.strength);
    return mark;
}
