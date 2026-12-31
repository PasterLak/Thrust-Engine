#include "lit.slang"
#include "layers.glsl"
#include "reflect.glsl"
#ifdef DRESSED
#include "dress.glsl"
#include "own.glsl"
#endif
#include "surface.glsl"
#include "paint.glsl"
#include "cutout.glsl"

void begin(vec4 position, bool front) {
    pixel = upward(position);
    frontFacing = front;
}

[shader("fragment")]
float4 surfaceFragment(MeshOut input, bool front : SV_IsFrontFace) : SV_Target {
    begin(input.position, front);
    vec4 picture = shadeSurface(input.uv, input.world, input.normal, input.origin);
#ifdef MOTION_BLUR
    if (frame.passing.x <= 0.0 && frame.moved.w > 0.0) picture.a = input.still;
#endif
    return picture;
}

[shader("fragment")]
float4 paintFragment(MeshOut input, bool front : SV_IsFrontFace) : SV_Target {
    begin(input.position, front);
    return shadePaint(call.rows[0], call.rows[1], call.rows[2], call.rows[3].x, input.world, input.normal, input.origin);
}

[shader("fragment")]
void holeFragment(DepthOut input) {
    cutHoles(input.uv);
}
