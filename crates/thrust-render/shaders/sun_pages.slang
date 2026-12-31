#include "clusters.slang"
#include "shadows.slang"

static const uint KEEP = 0;
static const uint REST = 1;
static const uint GIVE = 2;
static const uint MOVE = 3;
static const uint CHOOSE = 4;
static const uint NOBODY = 0xffffffff;
static const uint TAG_SHIFT = 10;
static const uint TAG_BITS = 10;

uint tagOf(SunHead* sun, uint entry) {
    int2 whole = (sun->first[entry / SUN_CELLS] + sunCellOf(sun, entry)) >> 6;
    uint2 tag = uint2(whole) & ((1u << TAG_BITS) - 1);
    return (tag.x | tag.y << TAG_BITS) << TAG_SHIFT;
}

bool stays(SunHead* sun, uint entry) {
    static const uint ALWAYS = 6;
    static const int REACH = 3;
    if (entry / SUN_CELLS < ALWAYS) return false;
    int2 away = sunCellOf(sun, entry) - int(SUN_SIDE / 2);
    return all(away >= -REACH) && all(away < REACH);
}

void keep(SunHead* sun, uint entry) {
    if (entry >= SUN_ENTRIES) return;
    if (sun->reset != 0) sun->entries[entry] = 0;
    uint held = sun->entries[entry];
    bool wanted = sun->seen[entry] == sun->turn || stays(sun, entry);
    if (held != 0 && (held & (((1u << (2 * TAG_BITS)) - 1) << TAG_SHIFT)) != tagOf(sun, entry)) {
        sun->pages[held & SUN_PAGE_MASK].owner = NOBODY;
        sun->entries[entry] = 0;
        held = 0;
    }
    if (!wanted) return;
    InterlockedAdd(sun->wanted, 1);
    if (held != 0) {
        sun->pages[held & SUN_PAGE_MASK].used = sun->turn;
        return;
    }
    uint place;
    InterlockedAdd(sun->asked, 1, place);
    if (place < SUN_PAGES) sun->asks[place] = entry;
}

void rest(SunHead* sun, uint page) {
    if (page >= SUN_PAGES) return;
    if (sun->reset != 0) sun->pages[page].owner = NOBODY;
    uint place;
    if (sun->pages[page].owner == NOBODY) {
        InterlockedAdd(sun->spare, 1, place);
        sun->spares[place] = page;
    } else if (sun->pages[page].used != sun->turn) {
        InterlockedAdd(sun->resting, 1, place);
        sun->rested[place] = page;
    }
}

void give(SunHead* sun, uint index) {
    static const float FULL = 0.9;
    static const float ROOMY = 0.7;
    if (index == 0) {
        sun->waiting[(sun->turn + 1) & 1] = 0;
        float share = float(sun->wanted) / float(SUN_PAGES);
        float coarser = sunCoarser(sun);
        coarser += share > FULL ? 0.06 : share < ROOMY ? -0.02 : 0.0;
        sun->coarser[(sun->turn + 1) & 1] = clamp(coarser, 0.0, 3.0);
    }
    if (index >= min(sun->asked, SUN_PAGES)) return;
    uint page;
    if (index < sun->spare) {
        page = sun->spares[index];
    } else if (index - sun->spare < sun->resting) {
        page = sun->rested[index - sun->spare];
        sun->entries[sun->pages[page].owner] = 0;
    } else {
        return;
    }
    uint entry = sun->asks[index];
    sun->pages[page] = SunPage(entry, sun->turn, 1);
    sun->entries[entry] = SUN_MAPPED | tagOf(sun, entry) | page;
}

void spoil(SunHead* sun, uint level, float2 center, float reach) {
    float2 middle = sunCell(sun, center, level);
    float wide = reach / float(1u << level) + SUN_BORDER / SUN_INNER;
    int2 from = max(int2(floor(middle - wide)), 0);
    int2 to = min(int2(floor(middle + wide)), int(SUN_SIDE - 1));
    if (any(from > to)) return;
    if ((to.x - from.x + 1) * (to.y - from.y + 1) > int(SUN_PAGES)) {
        for (uint page = 0; page < SUN_PAGES; page++) {
            uint owner = sun->pages[page].owner;
            if (owner == NOBODY || owner / SUN_CELLS != level) continue;
            int2 cell = sunCellOf(sun, owner);
            if (all(cell >= from) && all(cell <= to)) sun->pages[page].stale = 1;
        }
        return;
    }
    for (int y = from.y; y <= to.y; y++) {
        for (int x = from.x; x <= to.x; x++) {
            uint held = sun->entries[sunEntry(sun, level, int2(x, y))];
            if (held != 0) sun->pages[held & SUN_PAGE_MASK].stale = 1;
        }
    }
}

float3 unpacked(uint low, uint high, bool second) {
    return second ? float3(f16tof32(low >> 16), f16tof32(high), f16tof32(high >> 16)) : float3(f16tof32(low), f16tof32(low >> 16), f16tof32(high));
}

float3 axisOf(SunPose pose, uint axis) {
    if (axis == 0) return unpacked(pose.axes[0], pose.axes[1], false);
    if (axis == 1) return unpacked(pose.axes[1], pose.axes[2], true);
    return unpacked(pose.axes[3], pose.axes[4], false);
}

float reachOf(SunPose pose) {
    return f16tof32(pose.axes[4] >> 16);
}

SunPose poseOf(Frame* frame, AnimatedInstance instance, MeshRecord mesh) {
    SunPose pose;
    pose.center = anchored(place(instance.rows, mesh.center));
    bool casts = ((instance.packed >> 24) & 1) != 0 && mesh.clusterCount > 0;
    pose.packed = casts ? (instance.packed & 0xffffff) + 1 : 0;
    float3 x = float3(instance.rows[0].x, instance.rows[1].x, instance.rows[2].x) * mesh.radius;
    float3 y = float3(instance.rows[0].y, instance.rows[1].y, instance.rows[2].y) * mesh.radius;
    float3 z = float3(instance.rows[0].z, instance.rows[1].z, instance.rows[2].z) * mesh.radius;
    pose.axes[0] = f32tof16(x.x) | f32tof16(x.y) << 16;
    pose.axes[1] = f32tof16(x.z) | f32tof16(y.x) << 16;
    pose.axes[2] = f32tof16(y.y) | f32tof16(y.z) << 16;
    pose.axes[3] = f32tof16(z.x) | f32tof16(z.y) << 16;
    pose.axes[4] = f32tof16(z.z) | f32tof16(min(mesh.radius * stretch(instance.rows), 60000.0)) << 16;
    return pose;
}

bool same(SunPose one, SunPose other) {
    bool still = all(one.center == other.center) && one.packed == other.packed;
    for (uint i = 0; i < 5; i++) still = still && one.axes[i] == other.axes[i];
    return still;
}

bool strays(SunPose before, SunPose now, float step) {
    if (before.packed != now.packed) return true;
    bool moved = any(round(before.center / step) != round(now.center / step));
    for (uint axis = 0; axis < 3; axis++) moved = moved || any(round(axisOf(before, axis) / step) != round(axisOf(now, axis) / step));
    return moved;
}

uint shownMesh(Frame* frame, uint id) {
    uint kind = frame->instances[id].kind;
    return (kind == 5 || kind == 9 ? frame->animated[id].packed : frame->instances[id].packed) & 0xffffff;
}

void move(Frame* frame, uint id) {
    static const float STEP = 0.5;
    if (id >= frame->instanceCount) return;
    SunHead* sun = frame->sun;
    MeshRecord mesh = frame->raster->meshes[shownMesh(frame, id)];
    SunPose now = poseOf(frame, frame->animated[id], mesh);
    if (sun->reset != 0) {
        sun->poses[id] = now;
        return;
    }
    SunPose before = sun->poses[id];
    bool bends = has(mesh.traits, MESH_BENDS) && now.packed != 0;
    if (!bends && same(before, now)) return;
    sun->poses[id] = now;
    float3 home = anchored(float3(0.0));
    float2 from = sunFlat(sun, before.center - home);
    float2 to = sunFlat(sun, now.center - home);
    for (uint level = 0; level < SUN_LEVELS; level++) {
        float texel = SUN_TEXEL * float(1u << level);
        if (max(reachOf(before), reachOf(now)) < texel) break;
        if (!bends && !strays(before, now, texel * STEP)) continue;
        if (before.packed != 0) spoil(sun, level, from, reachOf(before));
        if (now.packed != 0) spoil(sun, level, to, reachOf(now));
    }
}

void choose(SunHead* sun, uint page) {
    static const uint REDRAWN = 128;
    if (page >= SUN_PAGES) return;
    SunPage held = sun->pages[page];
    if (held.owner == NOBODY || held.used != sun->turn || held.stale == 0) return;
    uint level = held.owner / SUN_CELLS;
    if ((sun->entries[held.owner] & SUN_READY) != 0) {
        if ((sun->due >> level & 1) == 0) return;
        InterlockedAdd(sun->waiting[(sun->turn + 1) & 1], 1);
        uint turns = sun->reset != 0 ? 1 : max((sun->waiting[sun->turn & 1] + REDRAWN - 1) / REDRAWN, 1);
        if ((page + sun->turn) % turns != 0) return;
    }
    uint place;
    InterlockedAdd(sun->dirty, 1, place);
    sun->drawing[place] = page;
    if (place % 32 == 0) InterlockedAdd(sun->draws[0], 1);
    sun->pages[page].stale = 0;
    sun->entries[held.owner] |= SUN_READY;
    int2 cell = sunCellOf(sun, held.owner);
    uint row = level * SUN_SIDE + uint(cell.y);
    if (cell.x < 32) InterlockedOr(sun->rows[row].x, 1u << cell.x);
    else InterlockedOr(sun->rows[row].y, 1u << (cell.x - 32));
    InterlockedOr(sun->levels, 1u << level);
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    SunHead* sun = frame->sun;
    switch (push.source) {
        case KEEP: keep(sun, id.x); break;
        case REST: rest(sun, id.x); break;
        case GIVE: give(sun, id.x); break;
        case MOVE: move(frame, id.x); break;
        case CHOOSE: choose(sun, id.x); break;
    }
}
