#include "shadow_common.slang"
#include "expansion.slang"

bool onMap(RoofHead* head, float3 center, float radius) {
    float4 p = float4(center, 1.0);
    return all(abs(float2(dot(head->rows[0], p), dot(head->rows[1], p))) <= 1.0 + radius * head->scale);
}

void offer(Frame* frame, uint id) {
    static const float FINE_TEXELS = 6.0;
    RoofHead* head = frame->roofs;
    AnimatedInstance instance = frame->animated[id];
    if (((instance.packed >> 24) & 1) == 0) return;
    uint kind = frame->instances[id].kind;
    MeshRecord mesh = frame->raster->meshes[(kind == 5 || kind == 9 ? instance.packed : frame->instances[id].packed) & 0xffffff];
    if (mesh.clusterCount == 0) return;
    float radius = mesh.radius * stretch(instance.rows);
    if (radius < head->texel || !onMap(head, place(instance.rows, mesh.center), radius)) return;
    uint2 detail = detailFor(mesh, radius / head->texel, FINE_TEXELS);
    uint first;
    InterlockedAdd(head->candidateCount, detail.y, first);
    uint end = min(first + detail.y, head->candidateLimit);
    if (first >= end) return;
    writeList(head->candidates, first, end - first, id, detail.x);
    InterlockedMax(head->groups[0], (end + 63) / 64);
}

void sort(Frame* frame, uint id) {
    static const float SMALLEST_CLUSTER = 0.7;
    RoofHead* head = frame->roofs;
    ClusterRef item = head->candidates[id];
    Cluster cluster = frame->raster->clusters[item.cluster];
    float4 rows[3] = frame->animated[item.instance].rows;
    float radius = cluster.radius * stretch(rows);
    bool cutout = (cluster.geometry & CLUSTER_CUTOUT) != 0;
    if (cutout || radius < head->texel * SMALLEST_CLUSTER || !onMap(head, place(rows, cluster.center), radius)) return;
    uint place;
    InterlockedAdd(head->drawn[0], 1, place);
    if (place >= head->limit / 2) return;
    head->items[listSlot(head->limit, 0, false, place)] = item;
    if (place % DRAW_ROW == 0) InterlockedAdd(head->draws[1], 1);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID, uint lane: SV_GroupIndex) {
    Frame* frame = push.frame;
    if (push.source == 0) {
        openLists(lane);
        if (id.x < frame->instanceCount) offer(frame, id.x);
        closeLists(frame->roofs->candidates, lane);
    } else if (id.x < min(frame->roofs->candidateCount, frame->roofs->candidateLimit)) {
        sort(frame, id.x);
    }
}
