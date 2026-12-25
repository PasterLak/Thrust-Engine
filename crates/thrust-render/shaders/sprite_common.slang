#include "sky.slang"

static const uint GLOW = 0;
static const uint SMOKE = 1;
static const uint STREAK = 2;
static const uint FIRE = 3;
static const uint CHIP = 4;
static const uint FLARE = 5;
static const uint SCORCH = 6;
static const uint CRATER = 7;
static const uint BURN = 8;
static const uint LAMP = 9;

struct Spot {
    float4 position: SV_Position;
    float2 place: PLACE;
    float3 world: WORLD;
    nointerpolation uint index: INDEX;
    nointerpolation float3 ambient: AMBIENT;
    nointerpolation float4 fog: FOG;
};
