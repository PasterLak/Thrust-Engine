#include "cluster_draw.slang"

uint localIndex(uint* words, uint start, uint corner) {
    uint place = start + corner;
    return (words[place / 4] >> ((place & 3) * 8)) & 255;
}

[shader("mesh")]
[numthreads(64, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<Corner, 64> corners,
          OutputPrimitives<Face, 124> faces, OutputIndices<uint3, 124> triangles) {
    Frame* frame = push.frame;
    RasterHead* head = frame->raster;
    uint list = uint(CUTOUT);
    uint index = group.y * DRAW_ROW + group.x + (push.source == 0 ? 0 : head->drawnBefore[list]);
    bool drawn = index < head->drawn[list];
    uint slot = CUTOUT ? head->limit - 1 - index : index;
    ClusterRef item = drawn ? head->visible[slot] : ClusterRef(0, 0);
    Cluster cluster = head->clusters[item.cluster];
    uint vertexCount = drawn ? cluster.counts & 0xffff : 0;
    uint triangleCount = drawn ? cluster.counts >> 16 : 0;
    SetMeshOutputCounts(max(vertexCount, FEWEST_TRIANGLES * 3), max(triangleCount, FEWEST_TRIANGLES));
    if (!drawn && thread < FEWEST_TRIANGLES) {
        Corner nothing = {};
        Face face = {};
        for (uint i = 0; i < 3; i++) corners[i] = nothing;
        triangles[0] = uint3(0, 1, 2);
        faces[0] = face;
    }
    if (!drawn) return;
    GeometryRecord geometry = frame->geometries[cluster.geometry & CLUSTER_GEOMETRY];
    uint* words = head->words + cluster.firstWord;
    if (thread < vertexCount) {
        uint source = (words[thread / 2] >> ((thread & 1) * 16)) & 0xffff;
        Vertex vertex = geometry.vertices[geometry.indices[cluster.firstTriangle * 3 + source]];
        float4 clip = transform(frame->viewProjection, place(frame->animated[item.instance].rows, vertex.position));
        float2 shift = frame->jitter * -2.0 / float2(frame->size);
        Corner corner;
        corner.position = screenUp(float4(clip.x + shift.x * clip.w, -clip.y + shift.y * clip.w, NEAR_PLANE, clip.w));
        corner.uv = vertex.uv;
        corner.albedo = frame->materials[geometry.material].albedo;
        corners[thread] = corner;
    }
    uint start = (vertexCount + 1) / 2 * 4;
    for (uint i = thread; i < triangleCount; i += 64) {
        triangles[i] = uint3(localIndex(words, start, i * 3), localIndex(words, start, i * 3 + 1), localIndex(words, start, i * 3 + 2));
        Face face = { ((slot << 7) | i) + 1 };
        faces[i] = face;
    }
}
