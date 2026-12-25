#include "flow_common.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->outputSize)) return;
    float4 color = images[frame->screen][id.xy];
    images[between()->now][id.xy] = color;
    if (between()->panel.x == 0) return;
    images[frame->screen][id.xy] = float4(withPanel(frame, between()->panel, id.xy, color.rgb), color.a);
}
