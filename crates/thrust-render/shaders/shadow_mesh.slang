#include "shadow_common.slang"

[shader("mesh")]
[numthreads(64, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<ShadowCorner, 64> corners, OutputIndices<uint3, 124> triangles) {
    Frame* frame = push.frame;
    RoofHead* head = frame->roofs;
    uint index = group.y * DRAW_ROW + group.x;
    bool drawn = index < min(head->drawn[uint(CUTOUT)], head->limit / 2);
    ClusterRef item = drawn ? head->items[listSlot(head->limit, 0, CUTOUT, index)] : ClusterRef(0, 0);
    Cluster cluster = frame->raster->clusters[item.cluster];
    uint vertexCount = drawn ? cluster.counts & 0xffff : 0;
    uint triangleCount = drawn ? cluster.counts >> 16 : 0;
    SetMeshOutputCounts(vertexCount, triangleCount);
    if (!drawn) return;
    GeometryRecord geometry = frame->geometries[cluster.geometry & CLUSTER_GEOMETRY];
    uint* words = frame->raster->words + cluster.firstWord;
    if (thread < vertexCount) {
        uint source = (words[thread / 2] >> ((thread & 1) * 16)) & 0xffff;
        Vertex vertex = geometry.vertices[geometry.indices[cluster.firstTriangle * 3 + source]];
        float4 p = float4(place(frame->animated[item.instance].rows, vertex.position), 1.0);
        corners[thread].position = float4(dot(head->rows[0], p), dot(head->rows[1], p), dot(head->rows[2], p), 1.0);
        corners[thread].uv = vertex.uv;
        corners[thread].albedo = frame->materials[geometry.material].albedo;
        corners[thread].footprint = head->texel;
    }
    uint start = (vertexCount + 1) / 2 * 4;
    for (uint i = thread; i < triangleCount; i += 64) {
        triangles[i] = uint3(localIndex(words, start, i * 3), localIndex(words, start, i * 3 + 1), localIndex(words, start, i * 3 + 2));
    }
}
