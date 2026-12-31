#include "dialect.slang"
#include "source.slang"
#include "copy.glsl"
#include "finish.glsl"
#include "board.glsl"

[shader("vertex")]
ScreenOut screenVertex(int number : SV_VulkanVertexID) {
    ScreenOut output;
    output.corner = vec2(number == 1 ? 3.0 : -1.0, number == 2 ? 3.0 : -1.0);
    output.position = vec4(output.corner, 0.0, 1.0);
    return output;
}

[shader("vertex")]
ScreenOut boardVertex(int number : SV_VulkanVertexID) {
    ScreenOut output;
    output.corner = vec2(float(number & 1), float(number >> 1));
    output.position = reversed(call.lens * vec4(output.corner - 0.5, 0.0, 1.0));
    return output;
}

[shader("fragment")]
float4 copyFragment(ScreenOut input) : SV_Target {
    return copyPicture(input.corner * 0.5 + 0.5, call.rows[0].xy, call.rows[0].z);
}

[shader("fragment")]
float4 overlayFragment(ScreenOut input) : SV_Target {
    return overlayTexel(input.corner * 0.5 + 0.5);
}

[shader("fragment")]
float4 boardFragment(ScreenOut input) : SV_Target {
    return shadeBoard(input.corner, call.rows[0].x);
}

[shader("fragment")]
float4 finishFragment(ScreenOut input) : SV_Target {
    pixel = vec2(input.position.x, call.rows[0].w - input.position.y);
    return finishPicture(input.corner * 0.5 + 0.5, call.rows[0].xy, call.rows[0].z);
}

[shader("fragment")]
float4 nothingFragment(ScreenOut input) : SV_Target {
    return float4(0.0);
}
