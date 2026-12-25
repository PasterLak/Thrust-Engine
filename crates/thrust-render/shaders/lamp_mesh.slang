#include "lamp_common.slang"

groupshared float3 spots[64];

uint localIndex(uint* words, uint start, uint corner) {
    uint place = start + corner;
    return (words[place / 4] >> ((place & 3) * 8)) & 255;
}

[shader("mesh")]
[numthreads(64, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<LampCorner, 64> corners,
          OutputPrimitives<LampFace, 124> faces, OutputIndices<uint3, 124> triangles) {
    Frame* frame = push.frame;
    LampHead* head = frame->interior.shadows;
    uint list = push.source * 2 + uint(CUTOUT);
    uint index = group.y * DRAW_ROW + group.x;
    bool drawn = index < min(head->drawn[list], head->limit / 2);
    ClusterRef item = drawn ? head->items[lampSlot(head, push.source, CUTOUT, index)] : ClusterRef(0, 0);
    Cluster cluster = frame->raster->clusters[item.cluster];
    uint vertexCount = drawn ? cluster.counts & 0xffff : 0;
    uint triangleCount = drawn ? cluster.counts >> 16 : 0;
    SetMeshOutputCounts(vertexCount, triangleCount);
    if (!drawn) return;
    LampView view = head->views[push.source];
    GeometryRecord geometry = frame->geometries[cluster.geometry & CLUSTER_GEOMETRY];
    float4 rows[3] = frame->animated[item.instance].rows;
    uint* words = frame->raster->words + cluster.firstWord;
    if (thread < vertexCount) {
        uint source = (words[thread / 2] >> ((thread & 1) * 16)) & 0xffff;
        Vertex vertex = geometry.vertices[geometry.indices[cluster.firstTriangle * 3 + source]];
        float3 spot = place(rows, vertex.position);
        float4 p = float4(spot, 1.0);
        spots[thread] = spot - view.center;
        corners[thread].position = float4(dot(view.rows[0], p), dot(view.rows[1], p), dot(view.rows[2], p), dot(view.rows[3], p));
        corners[thread].away = spots[thread];
        corners[thread].uv = vertex.uv;
        corners[thread].albedo = frame->materials[geometry.material].albedo;
    }
    GroupMemoryBarrierWithGroupSync();
    float turned = sign(dot(cross(rows[0].xyz, rows[1].xyz), rows[2].xyz));
    uint start = (vertexCount + 1) / 2 * 4;
    for (uint i = thread; i < triangleCount; i += 64) {
        uint3 corner = uint3(localIndex(words, start, i * 3), localIndex(words, start, i * 3 + 1), localIndex(words, start, i * 3 + 2));
        float3 a = spots[corner.x];
        triangles[i] = corner;
        faces[i].hidden = dot(cross(spots[corner.y] - a, spots[corner.z] - a), a) * turned < 0.0;
    }
}
