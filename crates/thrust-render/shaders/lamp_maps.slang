#ifndef THRUST_LAMP_MAPS
#define THRUST_LAMP_MAPS
#include "lights.slang"

static const float2 LAMP_ATLAS = float2(4096.0, 8192.0);
static const float LARGE_TILE = 1024.0;
static const float SMALL_TILE = 512.0;
static const uint LARGE_TILES = 20;
static const float TILE_BORDER = 4.0;

float compareTile(uint slot, float2 texel, float2 low, float2 high, float depth) {
    static const float2 TAPS[4] = { float2(-0.75, -0.25), float2(0.25, -0.75), float2(0.75, 0.25), float2(-0.25, 0.75) };
    float sum = 0.0;
    for (int i = 0; i < 4; i++) {
        float2 place = clamp(texel + TAPS[i], low, high) / LAMP_ATLAS;
        sum += textures[slot].SampleCmpLevelZero(comparers[6], place, depth);
    }
    return sum * 0.25;
}

float lampMap(Frame* frame, uint index, float3 position, float3 normal, float distance) {
    LampHead* head = frame->interior.shadows;
    uint place = index - frame->interior.firstLamp;
    if (head == nullptr || place >= LAMP_LIMIT_MAPS) return 1.0;
    LampMap shadow = head->maps[place];
    Light light = frame->lights[index];
    bool narrow = shadow.narrow != 0;
    float edge = max(light.shape.x, 0.05);
    float spread = narrow ? edge / sqrt(max(1.0 - edge * edge, 1e-4)) : 1.0;
    float3 away = position + normal * (0.002 + distance * 0.0006 / spread) - light.position;
    uint face = 0;
    float along;
    float2 side;
    if (narrow) {
        float3 axis = decodeVertexNormal(light.axis);
        float3 up = decodeVertexNormal(light.up);
        along = dot(away, axis);
        side = float2(dot(away, cross(axis, up)), dot(away, up));
    } else {
        float3 reach = abs(away);
        if (reach.x >= reach.y && reach.x >= reach.z) {
            face = away.x > 0.0 ? 0 : 1;
            side = float2(away.x > 0.0 ? away.z : -away.z, away.y);
            along = reach.x;
        } else if (reach.y >= reach.z) {
            face = away.y > 0.0 ? 2 : 3;
            side = float2(away.y > 0.0 ? away.x : -away.x, away.z);
            along = reach.y;
        } else {
            face = away.z > 0.0 ? 4 : 5;
            side = float2(away.z > 0.0 ? -away.x : away.x, away.y);
            along = reach.z;
        }
    }
    uint tile = shadow.tiles[face];
    if (tile == NO_TEXTURE || along <= shadow.near) return 1.0;
    bool large = tile < LARGE_TILES;
    float size = large ? LARGE_TILE : SMALL_TILE;
    uint spot = large ? tile : tile - LARGE_TILES;
    uint row = large ? 4 : 8;
    float2 corner = float2(float(spot % row), float(spot / row)) * size + float2(0.0, large ? 0.0 : LARGE_TILE * 5.0);
    float2 uv = float2(side.x, -side.y) * (spread * (size - TILE_BORDER) / size * 0.5 / along) + 0.5;
    return compareTile(frame->interior.lampAtlas, corner + uv * size, corner + 0.5, corner + size - 0.5, shadow.near / along);
}

#endif
