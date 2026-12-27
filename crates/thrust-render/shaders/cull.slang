#include "clusters.slang"
#include "ruts.slang"

void draw(RasterHead* head, ClusterRef item, uint phase, bool cutout) {
    uint list = uint(cutout);
    uint index;
    InterlockedAdd(head->drawn[list], 1, index);
    head->visible[cutout ? head->limit - 1 - index : index] = item;
    uint order = index - (phase == 0 ? 0 : head->drawnBefore[list]);
    if (order % DRAW_ROW == 0) InterlockedAdd(head->draws[(phase * 2 + list) * 3 + 1], 1);
}

void wait(RasterHead* head, ClusterRef item) {
    uint index;
    InterlockedAdd(head->waitingCount, 1, index);
    head->waiting[index] = item;
    if (index % 64 == 0) InterlockedAdd(head->secondGroups[0], 1);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    RasterHead* head = frame->raster;
    uint phase = push.source;
    if (id.x >= (phase == 0 ? min(head->candidateCount, head->limit) : head->waitingCount)) return;
    ClusterRef item = phase == 0 ? head->candidates[id.x] : head->waiting[id.x];
    if (item.instance == NO_INSTANCE) return;
    Cluster cluster = head->clusters[item.cluster];
    float4 rows[3] = frame->animated[item.instance].rows;
    float3 center = place(rows, cluster.center);
    float radius = cluster.radius * stretch(rows);
    if (phase == 0) {
        if (outsideView(frame, center, radius)) return;
        float4 before[3];
        for (int row = 0; row < 3; row++) before[row] = frame->previousTransforms[item.instance * 3 + row];
        if (frame->reset == 0 && behindPyramid(frame, frame->previousViewProjection, place(before, cluster.center), cluster.radius * stretch(before))) {
            wait(head, item);
            return;
        }
    } else if (behindPyramid(frame, frame->viewProjection, center, radius)) {
        return;
    }
    bool cutout = (cluster.geometry & CLUSTER_CUTOUT) != 0;
    if (!cutout && frame->decalNodeCount > 0) {
        uint material = frame->geometries[cluster.geometry & CLUSTER_GEOMETRY].material;
        cutout = (frame->materials[material].flags & FLAG_GRASS) != 0 && rutted(frame, center, radius);
    }
    draw(head, item, phase, cutout);
}
