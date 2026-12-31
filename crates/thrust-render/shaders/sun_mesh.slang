#include "shadow_common.slang"
#include "shadows.slang"

struct SunCorner {
    ShadowCorner corner;
    float inside[4]: SV_ClipDistance;
};

[shader("mesh")]
[numthreads(64, 1, 1)]
[outputtopology("triangle")]
void main(uint3 group: SV_GroupID, uint thread: SV_GroupIndex, OutputVertices<SunCorner, 64> corners, OutputIndices<uint3, 124> triangles) {
    static const uint INSTANCE_BITS = 22;
    Frame* frame = push.frame;
    SunHead* sun = frame->sun;
    uint index = group.y * DRAW_ROW + group.x;
    bool drawn = index < min(sun->drawn[uint(CUTOUT)], sun->limit / 2);
    ClusterRef item = drawn ? sun->items[listSlot(sun->limit, 0, CUTOUT, index)] : ClusterRef(0, 0);
    uint instance = item.instance & ((1u << INSTANCE_BITS) - 1);
    uint page = item.instance >> INSTANCE_BITS;
    Cluster cluster = frame->raster->clusters[item.cluster];
    uint vertexCount = drawn ? cluster.counts & 0xffff : 0;
    uint triangleCount = drawn ? cluster.counts >> 16 : 0;
    SetMeshOutputCounts(vertexCount, triangleCount);
    if (!drawn) return;
    GeometryRecord geometry = frame->geometries[cluster.geometry & CLUSTER_GEOMETRY];
    uint* words = frame->raster->words + cluster.firstWord;
    if (thread < vertexCount) {
        uint owner = sun->pages[page].owner;
        uint level = owner / SUN_CELLS;
        uint source = (words[thread / 2] >> ((thread & 1) * 16)) & 0xffff;
        Vertex vertex = geometry.vertices[geometry.indices[cluster.firstTriangle * 3 + source]];
        float3 p = place(frame->animated[instance].rows, vertex.position);
        float2 texel = (sunCell(sun, sunFlat(sun, p), level) - float2(sunCellOf(sun, owner))) * SUN_INNER + SUN_BORDER;
        float2 spot = (sunCorner(page) + texel) / (float2(SUN_GRID) * SUN_PAGE) * 2.0 - 1.0;
        corners[thread].corner.position = float4(spot, sunHeight(sun, p), 1.0);
        corners[thread].corner.uv = vertex.uv;
        corners[thread].corner.albedo = frame->materials[geometry.material].albedo;
        corners[thread].corner.footprint = SUN_TEXEL * float(1u << level);
        corners[thread].inside[0] = texel.x;
        corners[thread].inside[1] = texel.y;
        corners[thread].inside[2] = SUN_PAGE - texel.x;
        corners[thread].inside[3] = SUN_PAGE - texel.y;
    }
    uint start = (vertexCount + 1) / 2 * 4;
    for (uint i = thread; i < triangleCount; i += 64) {
        triangles[i] = uint3(localIndex(words, start, i * 3), localIndex(words, start, i * 3 + 1), localIndex(words, start, i * 3 + 2));
    }
}
