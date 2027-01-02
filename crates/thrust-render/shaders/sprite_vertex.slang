#include "sprite_common.slang"

float4 fogAt(Frame* frame, float3 center) {
    float3 away = center - frame->eye;
    float distance = length(away);
    float3 direction = away / max(distance, 1e-4);
    float density = 0.00012 + frame->mist * 0.00035 + frame->rain * 0.0022 + frame->snowfall * 0.0026;
    float amount = 1.0 - exp(-distance * density);
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03) + 0.05, direction.z));
    float4 fog = float4(skyRadiance(frame, bent, 4.0) * amount, 1.0 - amount);
    if ((frame->features & USE_VOLUME) == 0) return fog;
    float4 clip = projectClip(frame, center);
    float2 uv = saturate(float2(clip.x, -clip.y) / max(clip.w, 1e-3) * 0.5 + 0.5);
    float4 thick = sampleFog(frame->fogSum, uv, fogSlice(min(distance, FOG_FAR)) - 1.0);
    return float4(fog.rgb * thick.a + thick.rgb, fog.a * thick.a);
}

[shader("vertex")]
Spot main(uint corner: SV_VulkanVertexID, uint instance: SV_VulkanInstanceID) {
    static const float2 PLACES[6] = { float2(-1, -1), float2(1, -1), float2(1, 1), float2(1, 1), float2(-1, 1), float2(-1, -1) };
    Frame* frame = push.frame;
    uint index = push.source + instance;
    Sprite* sprite = frame->sprites->list + index;
    float2 place = PLACES[corner];
    float size = sprite->size;
    float3 center = sprite->position;
    float3 world;
    bool everywhere = false;
    if (sprite->shape == STREAK) {
        float3 tail = sprite->axis.xyz;
        float reach = length(tail);
        float3 along = reach > 1e-5 ? tail / reach : frame->up;
        float3 side = cross(along, normalize(frame->eye - (center + tail * 0.5)));
        float width = length(side);
        side = width > 1e-5 ? side / width : frame->right;
        world = lerp(center - along * size, center + tail + along * size, place.x * 0.5 + 0.5) + side * (size * place.y);
    } else if (sprite->shape >= SCORCH) {
        float radius = sprite->shape == LAMP ? size : size * 1.6;
        float share = radius / max(length(center - frame->eye), 1e-3);
        everywhere = share > (frame->bend.x > 0.0 ? 0.5 : 0.9);
        float wide = radius / sqrt(max(1.0 - share * share, 0.05)) * (1.0 + 0.2 * frame->bend.x);
        float3 view = normalize(center - frame->eye);
        float3 right = normalize(cross(view, frame->up));
        world = center + (right * place.x + cross(right, view) * place.y) * wide;
    } else {
        float2 turn = sprite->axis.xy;
        float2 turned = float2(place.x * turn.x - place.y * turn.y, place.x * turn.y + place.y * turn.x);
        world = center + (sideways(frame, center) * turned.x + frame->up * turned.y) * size;
    }
    float4 clip = projectClip(frame, world);
    float2 shift = frame->jitter * -2.0 / float2(frame->size);
    Spot spot;
    spot.position = float4(clip.x + shift.x * clip.w, -clip.y + shift.y * clip.w, clip.w * 0.5, clip.w);
    if (everywhere) spot.position = float4(place, 0.5, 1.0);
    spot.place = place;
    spot.world = world;
    spot.index = index;
    spot.ambient = skyRadiance(frame, float3(0.0, 1.0, 0.0), 7.0);
    spot.fog = fogAt(frame, center);
    return spot;
}
