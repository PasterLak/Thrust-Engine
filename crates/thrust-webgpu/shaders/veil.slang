#include "dialect.slang"
#include "maps.slang"
#include "material.slang"
#include "noise.glsl"
#include "veil.glsl"
#include "carried.slang"

[shader("fragment")]
float4 veilFragment(MeshOut input, bool front : SV_IsFrontFace) : SV_Target {
    pixel = upward(input.position);
    frontFacing = front;
    return shadeVeil(input.uv, input.world, input.normal);
}
