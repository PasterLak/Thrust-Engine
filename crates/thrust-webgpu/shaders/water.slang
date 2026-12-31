#include "lit.slang"
#include "water.glsl"

[shader("fragment")]
float4 waterFragment(MeshOut input) : SV_Target {
    pixel = upward(input.position);
    return shadeWater(input.uv, input.world);
}
