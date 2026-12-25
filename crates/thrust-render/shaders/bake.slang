#include "scene.slang"
#include "rooms.slang"

static const uint PATHS = 16;
static const int BOUNCES = 6;

float3 outside(float3 direction) {
    return direction.y > 0.0 ? float3(1.0) : float3(0.2, 0.22, 0.15);
}

void tracePath(Frame* frame, RoomRecord room, float3 origin, float3 direction, inout Random random, inout float3 lamp, inout float3 sky) {
    float3 kept = float3(1.0);
    for (int bounce = 0; bounce < BOUNCES; bounce++) {
        Hit hit = traceClosest(frame, origin, direction, 30.0, MASK_ROOMS, 0.02);
        float3 normal;
        bool cloth = false;
        if (hit.valid) {
            Surface seen = resolveMaterial(frame, hit, origin, direction, 0.02, false);
            if (has(seen.flags, FLAG_WINDOW)) {
                sky += kept * outside(direction);
                return;
            }
            if (has(seen.flags, FLAG_LAMP)) return;
            cloth = has(seen.flags, FLAG_CLOTH);
            kept *= min(seen.albedo, 0.85);
            normal = seen.normal;
            origin = offsetOrigin(seen.position, normal, 1.0);
            if (cloth && random.next() < 0.4) {
                normal = -normal;
                origin = offsetOrigin(seen.position, normal, 1.0);
            }
        } else {
            if (direction.z >= 0.0) return;
            float3 local = origin - room.origin;
            float3 leaving = local - direction * (local.z / direction.z);
            if (all(windowInset(room, leaving.xy) > 0.0)) {
                sky += kept * outside(direction);
                return;
            }
            kept *= float3(0.55, 0.53, 0.48);
            normal = float3(0.0, 0.0, 1.0);
            origin = room.origin + leaving + normal * 0.004;
        }
        float3 jitter = float3(random.next2(), random.next()) * 2.0 - 1.0;
        float3 toward;
        lamp += kept * lampLight(frame, room, origin, normal, cloth, true, jitter, toward);
        direction = cosineDirection(normal, random);
    }
}

bool buried(float3 origin, inout Random random) {
    uint inside = 0;
    for (int i = 0; i < 24; i++) {
        float3 direction = cosineDirection(i % 2 == 0 ? float3(0.0, 1.0, 0.0) : float3(0.0, -1.0, 0.0), random);
        RayDesc ray = { origin, 0.0, direction, 4.0 };
        RayQuery<RAY_FLAG_FORCE_OPAQUE> query;
        query.TraceRayInline(scene, RAY_FLAG_NONE, MASK_ROOMS, ray);
        query.Proceed();
        if (query.CommittedStatus() == COMMITTED_TRIANGLE_HIT && !query.CommittedTriangleFrontFace() && query.CommittedRayT() < 0.6) inside++;
    }
    return inside > 8;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint3 cell = uint3(id.x % ROOM_GRID.x, id.y, id.x / ROOM_GRID.x);
    if (cell.y >= ROOM_GRID.y || cell.z >= ROOM_GRID.z) return;
    RoomRecord room = frame->rooms[push.source];
    room.origin += frame->home;
    float3 local = roomCorner(room) + (room.size - 0.08) * float3(cell) / float3(ROOM_GRID - 1);
    float3 origin = room.origin + local;
    Random random = Random(id.xy, push.target, 17 + push.source);
    float4* sums = frame->bake + roomCell(cell);
    float valid = buried(origin, random) ? 0.0 : 1.0;
    for (uint face = 0; face < 6; face++) {
        float3 axis = float3(0.0);
        axis[face / 2] = face % 2 == 0 ? 1.0 : -1.0;
        float3 lamp = float3(0.0);
        float3 sky = float3(0.0);
        for (uint i = 0; i < PATHS; i++) tracePath(frame, room, origin, cosineDirection(axis, random), random, lamp, sky);
        sums[face] += float4(lamp / float(PATHS), valid);
        sums[face + 6] += float4(sky / float(PATHS), valid);
    }
}
