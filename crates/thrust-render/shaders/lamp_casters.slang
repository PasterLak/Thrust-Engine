#include "lamp_common.slang"
#include "expansion.slang"

static const uint VIEW_SHIFT = 25;
static const uint CLUSTER_MASK = (1u << VIEW_SHIFT) - 1;

bool lampFeels(LampView view, float3 center, float radius) {
    float3 away = center - view.center;
    float distance = length(away);
    if (distance > view.reach + radius || distance + radius < view.clearance) return false;
    float along = dot(view.rows[3].xyz, away);
    float2 aside = abs(float2(dot(view.rows[0].xyz, away), dot(view.rows[1].xyz, away)));
    float2 slack = float2(length(view.rows[0].xyz), length(view.rows[1].xyz));
    return along > -radius && all(aside - along <= radius * sqrt(slack * slack + 1.0));
}

void offer(Frame* frame, uint id, uint index) {
    AnimatedInstance instance = frame->animated[id];
    if (((instance.packed >> 24) & 1) == 0) return;
    MeshRecord mesh = frame->raster->meshes[instance.packed & 0xffffff];
    if (mesh.clusterCount == 0) return;
    LampHead* head = frame->interior.shadows;
    if (!lampFeels(head->views[index], place(instance.rows, mesh.center), mesh.radius * stretch(instance.rows))) return;
    uint first;
    InterlockedAdd(head->candidateCount, mesh.clusterCount, first);
    uint end = min(first + mesh.clusterCount, head->candidateLimit);
    if (first >= end) return;
    writeList(head->candidates, first, end - first, id, (index << VIEW_SHIFT) | mesh.firstCluster);
    InterlockedMax(head->groups[0], (end + 63) / 64);
}

void sort(Frame* frame, uint id) {
    LampHead* head = frame->interior.shadows;
    ClusterRef item = head->candidates[id];
    uint index = item.cluster >> VIEW_SHIFT;
    item.cluster &= CLUSTER_MASK;
    Cluster cluster = frame->raster->clusters[item.cluster];
    float4 rows[3] = frame->animated[item.instance].rows;
    if (!lampFeels(head->views[index], place(rows, cluster.center), cluster.radius * stretch(rows))) return;
    bool cutout = (cluster.geometry & CLUSTER_CUTOUT) != 0;
    uint list = index * 2 + uint(cutout);
    uint place;
    InterlockedAdd(head->drawn[list], 1, place);
    if (place >= head->limit / 2) return;
    head->items[listSlot(head->limit, index, cutout, place)] = item;
    if (place % DRAW_ROW == 0) InterlockedAdd(head->draws[list * 3 + 1], 1);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID, uint lane: SV_GroupIndex) {
    Frame* frame = push.frame;
    LampHead* head = frame->interior.shadows;
    if (push.source == 0) {
        openLists(lane);
        if (id.x < frame->instanceCount) offer(frame, id.x, id.y);
        closeLists(head->candidates, lane);
    } else if (id.x < min(head->candidateCount, head->candidateLimit)) {
        sort(frame, id.x);
    }
}
