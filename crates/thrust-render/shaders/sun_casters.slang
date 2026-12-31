#include "clusters.slang"
#include "expansion.slang"
#include "shadows.slang"

static const uint LEVEL_SHIFT = 28;
static const uint CLUSTER_MASK = (1u << LEVEL_SHIFT) - 1;
static const uint INSTANCE_BITS = 22;

struct Span {
    int2 from;
    int2 to;
};

bool span(SunHead* sun, uint level, float2 flat, float radius, out Span found) {
    float2 middle = sunCell(sun, flat, level);
    float wide = radius / float(1u << level) + SUN_BORDER / SUN_INNER;
    found.from = max(int2(floor(middle - wide)), 0);
    found.to = min(int2(floor(middle + wide)), int(SUN_SIDE - 1));
    return all(found.from <= found.to);
}

uint2 rowMask(SunHead* sun, uint level, Span span, int y) {
    uint2 row = sun->rows[level * SUN_SIDE + uint(y)];
    uint2 above = uint2(span.from.x >= 32 ? 0 : 0xffffffffu << span.from.x, span.from.x < 32 ? 0xffffffffu : 0xffffffffu << (span.from.x - 32));
    uint2 below = uint2(span.to.x >= 31 ? 0xffffffffu : (1u << (span.to.x + 1)) - 1, span.to.x < 32 ? 0 : 0xffffffffu >> (63 - span.to.x));
    return row & above & below;
}

bool meetsDirty(SunHead* sun, uint level, Span span) {
    for (int y = span.from.y; y <= span.to.y; y++) {
        if (any(rowMask(sun, level, span, y) != 0)) return true;
    }
    return false;
}

void drawAgain(SunHead* sun) {
    for (uint i = 0; i < sun->dirty; i++) sun->pages[sun->drawing[i]].stale = 1;
}

void offer(Frame* frame, uint id) {
    static const float SMALLEST_CASTER = 1.0;
    static const float SMALLEST_FAR = 3.0;
    static const uint FAR_LEVEL = 6;
    static const float FINE_TEXELS = 6.0;
    SunHead* sun = frame->sun;
    AnimatedInstance instance = frame->animated[id];
    if (sun->levels == 0 || ((instance.packed >> 24) & 1) == 0) return;
    uint kind = frame->instances[id].kind;
    MeshRecord mesh = frame->raster->meshes[(kind == 5 || kind == 9 ? instance.packed : frame->instances[id].packed) & 0xffffff];
    if (mesh.clusterCount == 0) return;
    float2 flat = sunFlat(sun, place(instance.rows, mesh.center));
    float radius = mesh.radius * stretch(instance.rows);
    for (uint level = 0; level < SUN_LEVELS; level++) {
        float across = radius / (SUN_TEXEL * float(1u << level));
        if (across < (level < FAR_LEVEL ? SMALLEST_CASTER : SMALLEST_FAR)) return;
        Span reach;
        if ((sun->levels >> level & 1) == 0 || !span(sun, level, flat, radius, reach) || !meetsDirty(sun, level, reach)) continue;
        uint2 detail = detailFor(mesh, across, FINE_TEXELS);
        uint first;
        InterlockedAdd(sun->candidateCount, detail.y, first);
        uint end = min(first + detail.y, sun->candidateLimit);
        if (first < sun->candidateLimit && first + detail.y > end) drawAgain(sun);
        if (first >= end) return;
        writeList(sun->candidates, first, end - first, id, level << LEVEL_SHIFT | detail.x);
        InterlockedMax(sun->groups[0], (end + 63) / 64);
    }
}

void draw(SunHead* sun, ClusterRef item, uint page, bool cutout) {
    uint place;
    InterlockedAdd(sun->drawn[uint(cutout)], 1, place);
    if (place >= sun->limit / 2) {
        sun->pages[page].stale = 1;
        return;
    }
    item.instance |= page << INSTANCE_BITS;
    sun->items[listSlot(sun->limit, 0, cutout, place)] = item;
    if (place % DRAW_ROW == 0) InterlockedAdd(sun->draws[(1 + uint(cutout)) * 3 + 1], 1);
}

void sort(Frame* frame, uint id) {
    static const float SMALLEST_CLUSTER = 0.7;
    SunHead* sun = frame->sun;
    ClusterRef item = sun->candidates[id];
    uint level = item.cluster >> LEVEL_SHIFT;
    item.cluster &= CLUSTER_MASK;
    Cluster cluster = frame->raster->clusters[item.cluster];
    float4 rows[3] = frame->animated[item.instance].rows;
    float radius = cluster.radius * stretch(rows);
    if (radius < SUN_TEXEL * float(1u << level) * SMALLEST_CLUSTER) return;
    Span reach;
    if (!span(sun, level, sunFlat(sun, place(rows, cluster.center)), radius, reach)) return;
    bool cutout = (cluster.geometry & CLUSTER_CUTOUT) != 0;
    for (int y = reach.from.y; y <= reach.to.y; y++) {
        uint2 row = rowMask(sun, level, reach, y);
        for (uint word = 0; word < 2; word++) {
            uint bits = word == 0 ? row.x : row.y;
            while (bits != 0) {
                uint bit = firstbitlow(bits);
                bits &= bits - 1;
                uint entry = sun->entries[sunEntry(sun, level, int2(int(word * 32 + bit), y))];
                draw(sun, item, entry & SUN_PAGE_MASK, cutout);
            }
        }
    }
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID, uint lane: SV_GroupIndex) {
    Frame* frame = push.frame;
    if (push.source == 0) {
        openLists(lane);
        if (id.x < frame->instanceCount) offer(frame, id.x);
        closeLists(frame->sun->candidates, lane);
    } else if (id.x < min(frame->sun->candidateCount, frame->sun->candidateLimit)) {
        sort(frame, id.x);
    }
}
