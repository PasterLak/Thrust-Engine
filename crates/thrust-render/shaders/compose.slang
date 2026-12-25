#include "composition.slang"

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->size)) return;
    Primary primary;
    primary.distance = images[frame->depth][id.xy].r;
    float4 normals = images[frame->normals][id.xy];
    primary.shading = decodeOct(normals.xy);
    primary.normal = decodeOct(normals.zw);
    float4 packed = images[frame->albedo][id.xy];
    primary.albedo = packed.rgb * packed.rgb;
    primary.roughness = packed.a;
    float4 material = images[frame->material][id.xy];
    primary.metal = material.x;
    primary.glow = material.y * material.y * 16.0;
    primary.kind = material.z;
    primary.occlusion = material.w;
    float2 uv = pixelUv(frame, id.xy);
    images[frame->hdr][id.xy] = composite(frame, id.xy, uv, primaryDirection(frame, uv), primary, images[push.source][id.xy]);
}
