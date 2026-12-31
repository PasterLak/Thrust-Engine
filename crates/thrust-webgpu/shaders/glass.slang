#include "lit.slang"
#include "layers.glsl"
#include "reflect.glsl"
#include "glass.glsl"

[shader("fragment")]
float4 tintFragment(MeshOut input, bool front : SV_IsFrontFace) : SV_Target {
    pixel = upward(input.position);
    frontFacing = front;
    return shadeTint(input.world, input.normal);
}

[shader("fragment")]
float4 glassFragment(MeshOut input, bool front : SV_IsFrontFace) : SV_Target {
    pixel = upward(input.position);
    frontFacing = front;
    return shadeGlass(input.world, input.normal);
}
