#include "lit.slang"
#include "globes.glsl"
#include "sky.glsl"

[shader("fragment")]
float4 skyFragment(ScreenOut input) : SV_Target {
    pixel = upward(input.position);
    return shadeSky(input.corner);
}
