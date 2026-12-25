#include "shadow_common.slang"
#include "expansion.slang"

static const uint VIEW_SHIFT = 28;
static const uint CLUSTER_MASK = (1u << VIEW_SHIFT) - 1;

bool mapNeeds(Frame* frame, uint index, float3 center, float radius) {
    static const float INNER = 0.8;
    ShadowHead* head = frame->shadows;
    ShadowView view = head->views[index];
    float4 p = float4(center, 1.0);
    float2 local = abs(float2(dot(view.rows[0], p), dot(view.rows[1], p)));
    if (any(local > 1.0 + radius * view.scale)) return false;
    if (index == 0 || index == ROOF_VIEW) return true;
    ShadowView inner = head->views[index - 1];
    local = abs(float2(dot(inner.rows[0], p), dot(inner.rows[1], p)));
    return any(local + radius * inner.scale > INNER);
}

void offer(Frame* frame, uint id) {
    static const float SMALLEST_CASTER = 1.0;
    static const float FINE_TEXELS = 6.0;
    AnimatedInstance instance = frame->animated[id];
    if (((instance.packed >> 24) & 1) == 0) return;
    MeshRecord mesh = frame->raster->meshes[frame->instances[id].kind == 5 ? instance.packed & 0xffffff : frame->instances[id].packed & 0xffffff];
    if (mesh.clusterCount == 0) return;
    float grown = stretch(instance.rows);
    float3 center = place(instance.rows, mesh.center);
    float radius = mesh.radius * grown;
    bool useful = reachesView(frame, center, radius);
    ShadowHead* head = frame->shadows;
    for (uint index = 0; index < SHADOW_VIEWS; index++) {
        ShadowView view = head->views[index];
        if (view.due == 0 || radius < view.texel * SMALLEST_CASTER || !(useful || index == ROOF_VIEW)) continue;
        if (!mapNeeds(frame, index, center, radius)) continue;
        float across = radius / view.texel;
        bool coarse = PI * across * across < FINE_TEXELS * float(mesh.triangles);
        uint start = coarse ? mesh.coarseCluster : mesh.firstCluster;
        uint count = coarse ? mesh.coarseCount : mesh.clusterCount;
        uint first;
        InterlockedAdd(head->candidateCount, count, first);
        uint end = min(first + count, head->candidateLimit);
        if (first >= end) return;
        writeList(head->candidates, first, end - first, id, (index << VIEW_SHIFT) | start);
        InterlockedMax(head->groups[0], (end + 63) / 64);
    }
}

static const float SMALLEST_CLUSTER = 0.7;

void sort(Frame* frame, uint id) {
    ShadowHead* head = frame->shadows;
    ClusterRef item = head->candidates[id];
    uint index = item.cluster >> VIEW_SHIFT;
    item.cluster &= CLUSTER_MASK;
    Cluster cluster = frame->raster->clusters[item.cluster];
    float4 rows[3] = frame->animated[item.instance].rows;
    float3 center = place(rows, cluster.center);
    float radius = cluster.radius * stretch(rows);
    if (radius < head->views[index].texel * SMALLEST_CLUSTER) return;
    bool cutout = (cluster.geometry & CLUSTER_CUTOUT) != 0;
    if (index == ROOF_VIEW ? cutout : !reachesView(frame, center, radius)) return;
    if (!mapNeeds(frame, index, center, radius)) return;
    uint list = index * 2 + uint(cutout);
    uint place;
    InterlockedAdd(head->drawn[list], 1, place);
    if (place >= head->limit / 2) return;
    head->items[shadowSlot(head, index, cutout, place)] = item;
    if (place % DRAW_ROW == 0) InterlockedAdd(head->draws[list * 3 + 1], 1);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID, uint lane: SV_GroupIndex) {
    Frame* frame = push.frame;
    if (push.source == 0) {
        openLists(lane);
        if (id.x < frame->instanceCount) offer(frame, id.x);
        closeLists(frame->shadows->candidates, lane);
    } else if (id.x < min(frame->shadows->candidateCount, frame->shadows->candidateLimit)) {
        sort(frame, id.x);
    }
}
