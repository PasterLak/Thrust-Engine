#include "common.slang"

float3 morphNormal(uint packed) {
    return (float3(uint3(packed, packed >> 10, packed >> 20) & 1023) - 511.0) * (4.0 / 1022.0);
}

uint encodeVertexNormal(float3 normal) {
    normal /= max(abs(normal.x) + abs(normal.y) + abs(normal.z), 1e-20);
    float2 side = select(normal.xy >= 0.0, float2(1.0), float2(-1.0));
    float2 flat = normal.z < 0.0 ? (1.0 - abs(normal.yx)) * side : normal.xy;
    int2 packed = int2(round(clamp(flat, -1.0, 1.0) * 32767.0));
    return (uint(packed.x) & 0xffff) | (uint(packed.y) << 16);
}

static const uint FRESH = 1u << 31;

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    SkinRecord record = push.frame->skins[push.source];
    if (id.x >= record.count) return;
    Vertex vertex = record.rest[id.x];
    float3 position = vertex.position;
    float3 normal = decodeVertexNormal(vertex.normal);
    float4* bones = record.bones[push.target];
    uint2* active = (uint2*)(bones + record.boneCount * 3);
    for (uint i = 0; i < (push.stepSize & ~FRESH); i++) {
        uint target = active[i].x - record.firstMorph;
        if (target >= record.morphCount) continue;
        MorphDelta delta = record.morphs[target * record.count + id.x];
        float weight = asfloat(active[i].y);
        position += delta.position * weight;
        normal += morphNormal(delta.normal) * weight;
    }
    Influence influence = record.influences[id.x];
    float4 rows[3] = { float4(0.0), float4(0.0), float4(0.0) };
    for (uint i = 0; i < 4; i++) {
        uint shift = (i & 1) * 16;
        float weight = float((influence.weights[i / 2] >> shift) & 0xffff) / 65535.0;
        if (weight <= 0.0) continue;
        uint bone = (influence.binds[i / 2] >> shift) & 0xffff;
        for (uint row = 0; row < 3; row++) rows[row] += bones[bone * 3 + row] * weight;
    }
    float4 place = float4(position, 1.0);
    vertex.position = float3(dot(rows[0], place), dot(rows[1], place), dot(rows[2], place));
    float3 turned = float3(dot(rows[0].xyz, normal), dot(rows[1].xyz, normal), dot(rows[2].xyz, normal));
    vertex.normal = encodeVertexNormal(normalize(turned));
    float3* earlier = (float3*)((uint*)record.target + record.earlier / 4);
    earlier[id.x] = (push.stepSize & FRESH) != 0 ? vertex.position : record.target[id.x].position;
    record.target[id.x] = vertex;
}
