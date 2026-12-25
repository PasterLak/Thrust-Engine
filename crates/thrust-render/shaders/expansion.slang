#ifndef THRUST_EXPANSION
#define THRUST_EXPANSION
#include "clusters.slang"

static const uint GROUP = 64;
static const uint LANE_SHARE = 16;
static const uint MOST_LONG = 256;

struct LongList {
    uint first;
    uint count;
    uint instance;
    uint cluster;
};

groupshared LongList longLists[MOST_LONG];
groupshared uint longCount;

void openLists(uint lane) {
    if (lane == 0) longCount = 0;
    GroupMemoryBarrierWithGroupSync();
}

void writeList(ClusterRef* target, uint first, uint count, uint instance, uint cluster) {
    uint own = count;
    if (count > LANE_SHARE) {
        uint place;
        InterlockedAdd(longCount, 1, place);
        if (place < MOST_LONG) {
            longLists[place] = LongList(first, count, instance, cluster);
            own = 0;
        }
    }
    for (uint i = 0; i < own; i++) target[first + i] = ClusterRef(instance, cluster + i);
}

void closeLists(ClusterRef* target, uint lane) {
    GroupMemoryBarrierWithGroupSync();
    uint count = min(longCount, MOST_LONG);
    for (uint list = 0; list < count; list++) {
        LongList long = longLists[list];
        for (uint i = lane; i < long.count; i += GROUP) target[long.first + i] = ClusterRef(long.instance, long.cluster + i);
    }
}

#endif
