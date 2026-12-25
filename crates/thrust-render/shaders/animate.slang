#include "expansion.slang"

void pose(Frame* frame, InstanceRecord record, float time, out float4 rows[3]) {
    rows = record.rows;
    float wind = frame->wind;
    float2 heading = frame->windHeading;
    float3 origin = float3(rows[0].w, rows[1].w, rows[2].w);
    float seed = hash21(origin.xz * 1.7);
    if (record.kind == 1) {
        float lift = length(float3(rows[0].y, rows[1].y, rows[2].y));
        float push = gust(frame, origin.xz + seed * 3.0, time) + wind * 0.2 * sin(time * (2.1 + seed) + seed * 40.0);
        float cross = wind * 0.3 * sin(time * (1.3 + seed * 0.6) + seed * 17.0);
        lift *= 1.0 - frame->snow * record.motion.z;
        for (int row = 0; row < 3; row++) rows[row].y *= 1.0 - frame->snow * record.motion.z;
        float strength = record.motion.x * lift;
        rows[0].y += strength * (heading.x * push - heading.y * cross);
        rows[2].y += strength * (heading.y * push + heading.x * cross);
    } else if (record.kind == 2) {
        float roll = record.motion.x * sin(time * 1.1 + seed * 20.0) * (0.4 + wind);
        float pitch = record.motion.x * 0.5 * sin(time * 0.83 + seed * 31.0) * (0.4 + wind);
        rows[1].w += 0.05 * sin(time * 0.9 + seed * 11.0) * (0.4 + wind);
        float4 x = rows[0];
        float4 y = rows[1];
        float4 z = rows[2];
        rows[0].xyz = x.xyz - y.xyz * roll;
        rows[1].xyz = y.xyz + x.xyz * roll + z.xyz * pitch;
        rows[2].xyz = z.xyz - y.xyz * pitch;
    } else if (record.kind == 7) {
        rows[1].w -= (1.0 - saturate(frame->snow)) * record.motion.x;
    } else if (record.kind == 3) {
        float radius = record.motion.x;
        float angle = time * record.motion.y + record.motion.z;
        float wobble = 1.0 + 0.25 * sin(angle * 0.37 + record.motion.z * 3.0);
        float turn = sign(record.motion.y);
        float3 center = origin + float3(cos(angle), 0.0, sin(angle)) * radius * wobble;
        center.y += sin(angle * 0.7 + record.motion.z * 5.0) * 3.0;
        float3 forward = float3(-sin(angle), 0.0, cos(angle)) * turn;
        float3 outward = float3(cos(angle), 0.0, sin(angle));
        float3 up = normalize(float3(0.0, 1.0, 0.0) - outward * 0.35);
        float3 right = cross(up, forward);
        float active = smoothstep(-0.2, 0.5, sin(time * 0.31 + record.motion.z * 7.0));
        float flap = record.motion.w * (0.12 + active * 0.55 * sin(time * 7.5 + record.motion.z * 13.0));
        float3 wing = right * cos(flap) + up * sin(flap);
        float3 lift = up * cos(flap) - right * sin(flap);
        float size = length(float3(rows[0].x, rows[1].x, rows[2].x));
        rows[0] = float4(wing.x * size, lift.x * size, forward.x * size, center.x);
        rows[1] = float4(wing.y * size, lift.y * size, forward.y * size, center.y);
        rows[2] = float4(wing.z * size, lift.z * size, forward.z * size, center.z);
    }
}

bool outOfSeason(Frame* frame, InstanceRecord record) {
    if (record.kind == 7) return frame->snow < 0.06;
    if (record.kind != 1) return false;
    float bare = 0.2 + 0.5 * hash21(float2(record.rows[0].w, record.rows[2].w));
    return frame->snow * record.motion.z > 0.9 || record.motion.w > 0.0 && frame->snow > bare;
}

void drift(InstanceRecord record, float time, out float4 rows[3]) {
    rows = record.rows;
    float phase = record.motion.x;
    float age = frac(time / record.motion.y + phase);
    float size = smoothstep(0.0, 0.7, age) * (1.0 - smoothstep(0.85, 1.0, age));
    float turn = time * record.motion.z * (0.4 + frac(phase * 37.0));
    float2 around = float2(rows[0].w, rows[2].w);
    rows[0].w = around.x * cos(turn) - around.y * sin(turn) + sin(time * 0.21 + phase * 71.0) * record.motion.w;
    rows[2].w = around.x * sin(turn) + around.y * cos(turn) + sin(time * 0.17 + phase * 53.0) * record.motion.w;
    rows[1].w += sin(time * 0.19 + phase * 91.0) * record.motion.w;
    for (int row = 0; row < 3; row++) rows[row].xyz *= max(size, 0.01);
}

float gapTo(float2 eye, float2 center, float size) {
    return length(max(abs(eye - center) - size * 0.5, 0.0));
}

bool detailVisible(InstanceRecord record, float2 eye) {
    float size = record.motion.x;
    float range = record.motion.y;
    float2 center = float2(record.rows[0].w, record.rows[2].w);
    float2 parent = (floor(center / (size * 2.0)) + 0.5) * size * 2.0;
    bool refined = record.motion.z == 0.0 && gapTo(eye, center, size) < range * size;
    bool reached = record.motion.w != 0.0 || gapTo(eye, parent, size * 2.0) < range * size * 2.0;
    return reached && !refined;
}

void park(inout AnimatedInstance output, uint index) {
    if (!PARK_HIDDEN || (output.packed >> 24) != 0) return;
    output.packed |= 0x80000000;
    output.rows[0] = float4(0.01, 0.0, 0.0, float(index & 127));
    output.rows[1] = float4(0.0, 0.01, 0.0, -900.0);
    output.rows[2] = float4(0.0, 0.0, 0.01, float(index >> 7));
}

uint primaryMask(Frame* frame) {
    return frame->rain > 0.05 ? 7 : 3;
}

bool offerClusters(RasterHead* head, uint index, uint firstCluster, uint clusterCount) {
    uint first;
    InterlockedAdd(head->candidateCount, clusterCount, first);
    if (first >= head->limit) return false;
    uint end = min(first + clusterCount, head->limit);
    bool fits = first + clusterCount <= head->limit;
    writeList(head->candidates, first, end - first, fits ? index : NO_INSTANCE, firstCluster);
    InterlockedMax(head->firstGroups[0], (end + 63) / 64);
    return fits;
}

float pixelRadius(Frame* frame, float3 center, float radius) {
    float distance = length(center - frame->eye);
    return distance > radius ? radius / max(distance, 1e-3) * float(frame->size.y) / frame->tanY * 0.5 : FAR;
}

bool sendToRaster(Frame* frame, uint index, AnimatedInstance instance, MeshRecord mesh) {
    static const float PIXELS_PER_TRIANGLE = 3.0;
    static const float COARSE_PIXELS = 8.0;
    if (mesh.clusterCount == 0 || has(mesh.traits, MESH_UNBOUNDED) || (has(mesh.traits, MESH_DRIPS) && frame->rain > 0.0)) return false;
    float3 center = place(instance.rows, mesh.center);
    float radius = mesh.radius * stretch(instance.rows);
    float across = pixelRadius(frame, center, radius);
    float density = PI * across * across / float(mesh.triangles);
    if (density < PIXELS_PER_TRIANGLE) return false;
    RasterHead* head = frame->raster;
    uint first;
    if (density < COARSE_PIXELS) {
        InterlockedAdd(head->fineCount, mesh.clusterCount, first);
        if (first + mesh.clusterCount > head->limit / 2) return false;
    }
    return offerClusters(head, index, mesh.firstCluster, mesh.clusterCount);
}

static const float FAINTEST = 0.12;
static const float FINE_PIXELS = 3.0;

void choosePath(Frame* frame, uint index, inout AnimatedInstance instance, MeshRecord mesh, bool trampled) {
    if (frame->raster == nullptr || ((instance.packed >> 24) & primaryMask(frame)) == 0) return;
    float3 center = place(instance.rows, mesh.center);
    float radius = mesh.radius * stretch(instance.rows) * (trampled ? 1.5 : 1.0);
    if (outsideView(frame, center, radius)) return;
    if ((frame->features & USE_DIRECT) != 0) {
        float across = pixelRadius(frame, center, radius);
        if (across < FAINTEST || mesh.clusterCount == 0) return;
        bool coarse = PI * across * across < FINE_PIXELS * float(mesh.triangles);
        offerClusters(frame->raster, index, coarse ? mesh.coarseCluster : mesh.firstCluster, coarse ? mesh.coarseCount : mesh.clusterCount);
        return;
    }
    if (!trampled && sendToRaster(frame, index, instance, mesh)) return;
    markTraced(frame, center, radius);
    instance.packed |= TRACED_BIT;
}

MeshRecord meshOf(Frame* frame, uint packed) {
    if (frame->raster == nullptr) return {};
    return frame->raster->meshes[packed & 0xffffff];
}

bool staysUnseen(Frame* frame, InstanceRecord record) {
    static const float SWAY = 1.5;
    if (record.kind > 1) return false;
    MeshRecord mesh = frame->raster->meshes[record.packed & 0xffffff];
    float reach = SWAY * stretch(record.rows);
    return !reachesView(frame, place(record.rows, mesh.center), mesh.radius * reach + length(mesh.center) * (reach - reach / SWAY));
}

void animate(Frame* frame, uint3 id) {
    if (id.x >= frame->instanceCount) return;
    InstanceRecord record = frame->instances[id.x];
    AnimatedInstance output;
    if (record.kind == 5) {
        GuideRecord guide = frame->guides[uint(record.motion.x)];
        output.rows = guide.now;
        output.packed = guide.packed;
        output.flags = 1u << 24;
        output.blas = guide.blas;
        choosePath(frame, id.x, output, meshOf(frame, guide.packed), false);
        park(output, id.x);
        frame->animated[id.x] = output;
        for (int row = 0; row < 3; row++) frame->previousTransforms[id.x * 3 + row] = guide.before[row];
        return;
    }
    if (record.kind == 6) {
        drift(record, frame->time, output.rows);
        output.packed = record.packed;
        output.flags = 1u << 24;
        output.blas = record.blas;
        choosePath(frame, id.x, output, meshOf(frame, record.packed), false);
        park(output, id.x);
        frame->animated[id.x] = output;
        float4 earlier[3];
        drift(record, frame->previousTime, earlier);
        for (int row = 0; row < 3; row++) frame->previousTransforms[id.x * 3 + row] = earlier[row];
        return;
    }
    if ((frame->features & USE_DIRECT) != 0 && frame->reset == 0 && staysUnseen(frame, record)) return;
    pose(frame, record, frame->time, output.rows);
    bool hidden = outOfSeason(frame, record) || record.kind == 4 && !detailVisible(record, frame->eye.xz);
    output.packed = hidden ? record.packed & 0xffffff : record.packed;
    output.flags = 1u << 24;
    output.blas = record.blas;
    bool trampled = false;
    if (record.kind == 1 && record.motion.y > 0.0 && frame->tracks != nullptr) {
        for (uint i = 0; i < TRAMPLE_SLOTS; i++) {
            TrampleSlot slot = frame->tracks->slots[i];
            if (slot.instance != id.x) continue;
            output.packed = (output.packed & 0xff000000) | slot.geometry;
            output.blas = slot.blas;
            trampled = true;
        }
    }
    choosePath(frame, id.x, output, meshOf(frame, record.packed), trampled);
    park(output, id.x);
    frame->animated[id.x] = output;
    float4 before[3];
    pose(frame, record, frame->previousTime, before);
    for (int row = 0; row < 3; row++) frame->previousTransforms[id.x * 3 + row] = before[row];
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID, uint lane: SV_GroupIndex) {
    Frame* frame = push.frame;
    openLists(lane);
    animate(frame, id);
    if (frame->raster != nullptr) closeLists(frame->raster->candidates, lane);
}
