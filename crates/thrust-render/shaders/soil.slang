#include "common.slang"

static const uint SIDE = 35;
static const uint COUNT = SIDE * SIDE;

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    if (id.x >= COUNT) return;
    SoilHead* soil = push.frame->soil;
    SoilJob job = soil->jobs[push.source];
    uint index = job.slot * COUNT + id.x;
    GroundVertex source = soil->sources[index];
    float scale = job.radius / 32767.0;
    float3 position = float3(source.place.xyz) * scale;
    float share = saturate(length(job.way + position) / job.fades * 10.0 - 9.0);
    float3 normal = lerp(decodeVertexNormal(source.normals.x), decodeVertexNormal(source.normals.y), share);
    Vertex vertex;
    vertex.position = position + float3(source.slide.xyz) * (scale * share);
    vertex.normal = encodeVertexNormal(normalize(normal));
    vertex.uv = asfloat(source.look);
    soil->targets[index] = vertex;
}
