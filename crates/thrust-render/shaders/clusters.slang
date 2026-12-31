#ifndef THRUST_CLUSTERS
#define THRUST_CLUSTERS
#include "common.slang"

[[vk::binding(0)]] Texture2D<uint> identifiers[];

static const float NEAR_PLANE = 0.02;
static const uint NO_INSTANCE = 0xffffffff;
static const uint TRACED_BIT = 1u << 29;
static const uint CLUSTER_GEOMETRY = 0xffffff;
static const uint CLUSTER_CUTOUT = 1u << 31;
static const uint MESH_DRIPS = 1;
static const uint MESH_UNBOUNDED = 2;
static const uint MESH_BENDS = 4;
static const uint DRAW_ROW = 256;
static const uint2 PYRAMID_SIZE = uint2(512, 256);
static const uint PYRAMID_LEVELS = 6;
static const uint2 CLOSENESS_SIZE = uint2(128, 64);
static const uint CLOSENESS_LEVELS = 7;

uint2 detailFor(MeshRecord mesh, float across, float fine) {
    static const float COARSE_SHARE = 8.0;
    float triangles = PI * across * across / fine;
    if (triangles >= float(mesh.triangles)) return uint2(mesh.firstCluster, mesh.clusterCount);
    if (triangles * COARSE_SHARE >= float(mesh.triangles)) return uint2(mesh.coarseCluster, mesh.coarseCount);
    return uint2(mesh.farCluster, mesh.farCount);
}

float3 place(float4 rows[3], float3 p) {
    float4 q = float4(p, 1.0);
    return float3(dot(rows[0], q), dot(rows[1], q), dot(rows[2], q));
}

float stretch(float4 rows[3]) {
    float3 x = float3(rows[0].x, rows[1].x, rows[2].x);
    float3 y = float3(rows[0].y, rows[1].y, rows[2].y);
    float3 z = float3(rows[0].z, rows[1].z, rows[2].z);
    float xy = abs(dot(x, y));
    float yz = abs(dot(y, z));
    float zx = abs(dot(z, x));
    return sqrt(max(dot(x, x) + xy + zx, max(dot(y, y) + xy + yz, dot(z, z) + yz + zx)));
}

bool outsideView(Frame* frame, float3 center, float radius) {
    float3 offset = center - frame->eye;
    float ahead = dot(offset, frame->forward);
    if (ahead + radius < NEAR_PLANE) return true;
    float2 margin = 1.0 + 2.0 / float2(frame->size);
    float2 open = float2(frame->tanX, frame->tanY) * margin;
    float2 aside = abs(float2(dot(offset, frame->right), dot(offset, frame->up)));
    return any(aside > ahead * open + radius * sqrt(1.0 + open * open));
}

bool reachesView(Frame* frame, float3 center, float radius) {
    static const float SLACK = 1.04;
    float3 offset = center - frame->eye;
    float3 away = -frame->lightDirection;
    float2 open = float2(frame->tanX, frame->tanY) * SLACK;
    float3 inward[5] = {
        frame->forward,
        frame->forward * open.x - frame->right,
        frame->forward * open.x + frame->right,
        frame->forward * open.y - frame->up,
        frame->forward * open.y + frame->up,
    };
    for (int i = 0; i < 5; i++) {
        if (dot(offset, inward[i]) < -radius * length(inward[i]) && dot(away, inward[i]) <= 0.0) return false;
    }
    return true;
}

bool screenBounds(Frame* frame, float4 columns[4], float3 center, float radius, out float2 from, out float2 to) {
    from = 0.0;
    to = 1.0;
    float4 clip = transform(columns, center);
    float nearest = clip.w - radius;
    if (nearest <= NEAR_PLANE) return false;
    float2 grown = radius * float2(length(float3(columns[0].x, columns[1].x, columns[2].x)),
                                   length(float3(columns[0].y, columns[1].y, columns[2].y)));
    float2 low = clip.xy - grown;
    float2 high = clip.xy + grown;
    low = min(low / nearest, low / (clip.w + radius));
    high = max(high / nearest, high / (clip.w + radius));
    float2 pixel = 1.0 / float2(frame->size);
    from = saturate(float2(low.x, -high.y) * 0.5 + 0.5 - pixel);
    to = saturate(float2(high.x, -low.y) * 0.5 + 0.5 + pixel);
    return true;
}

uint levelStart(uint2 size, uint level) {
    uint start = 0;
    for (uint i = 0; i < level; i++) start += (size.x >> i) * (size.y >> i);
    return start;
}

uint coveringLevel(uint2 size, float2 from, float2 to) {
    float2 wide = (to - from) * float2(size);
    return uint(max(ceil(log2(max(max(wide.x, wide.y), 1.0) / 2.0)), 0.0));
}

void markTraced(Frame* frame, float3 center, float radius) {
    float2 from;
    float2 to;
    screenBounds(frame, frame->viewProjection, center, radius, from, to);
    if (any(from >= to)) return;
    uint level = min(coveringLevel(CLOSENESS_SIZE, from, to), CLOSENESS_LEVELS - 1);
    uint2 size = CLOSENESS_SIZE >> level;
    uint2 first = min(uint2(from * float2(size)), size - 1);
    uint2 last = min(uint2(to * float2(size)), size - 1);
    uint* cells = frame->raster->closeness + levelStart(CLOSENESS_SIZE, level);
    uint value = asuint(1.0 / max(length(center - frame->eye) * 0.9999 - radius, 1e-3));
    for (uint y = first.y; y <= last.y; y++) {
        for (uint x = first.x; x <= last.x; x++) InterlockedMax(cells[y * size.x + x], value);
    }
}

bool mayTrace(Frame* frame, uint2 pixel, float limit) {
    uint closest = 0;
    uint* cells = frame->raster->closeness;
    for (uint level = 0; level < CLOSENESS_LEVELS; level++) {
        uint2 size = CLOSENESS_SIZE >> level;
        uint2 cell = min(pixel * size / frame->size, size - 1);
        closest = max(closest, cells[cell.y * size.x + cell.x]);
        cells = cells + size.x * size.y;
    }
    return asfloat(closest) * limit > 1.0;
}

bool behindPyramid(Frame* frame, float4 columns[4], float3 center, float radius) {
    float2 from;
    float2 to;
    if (!screenBounds(frame, columns, center, radius, from, to) || any(from >= to)) return false;
    float nearest = transform(columns, center).w - radius;
    uint level = coveringLevel(PYRAMID_SIZE, from, to);
    if (level >= PYRAMID_LEVELS) return false;
    uint2 size = PYRAMID_SIZE >> level;
    uint2 first = min(uint2(from * float2(size)), size - 1);
    uint2 last = min(uint2(to * float2(size)), size - 1);
    float* texels = frame->raster->pyramid + levelStart(PYRAMID_SIZE, level);
    float farthest = 1.0;
    for (uint y = first.y; y <= last.y; y++) {
        for (uint x = first.x; x <= last.x; x++) farthest = min(farthest, texels[y * size.x + x]);
    }
    return NEAR_PLANE / nearest < farthest;
}

uint listSlot(uint limit, uint view, bool cutout, uint index) {
    return cutout ? (view + 1) * limit - 1 - index : view * limit + index;
}

uint localIndex(uint* words, uint start, uint corner) {
    uint place = start + corner;
    return (words[place / 4] >> ((place & 3) * 8)) & 255;
}

#endif
