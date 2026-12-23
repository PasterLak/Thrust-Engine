#ifndef THRUST_ROOMS
#define THRUST_ROOMS

static const uint3 ROOM_GRID = uint3(32, 18, 28);
static const uint ROOM_WORDS = 12;
static const float LAMP_POWER = 3.0;
static const float LAMP_RADIUS = 0.1;

uint roomCell(uint3 cell) {
    return ((cell.z * ROOM_GRID.y + cell.y) * ROOM_GRID.x + cell.x) * ROOM_WORDS;
}

float3 roomCorner(RoomRecord room) {
    return float3(room.size.x * -0.5, 0.0, 0.0) + 0.04;
}

float3 unpackLight(uint packed) {
    float scale = exp2(float(packed >> 27) - 24.0);
    return float3(packed & 511, (packed >> 9) & 511, (packed >> 18) & 511) * scale;
}

float3 bakedLight(uint* cells, uint3 cell, uint set, float3 weights, bool3 below) {
    uint at = roomCell(cell) + set * 6;
    return unpackLight(cells[at + uint(below.x)]) * weights.x + unpackLight(cells[at + 2 + uint(below.y)]) * weights.y +
           unpackLight(cells[at + 4 + uint(below.z)]) * weights.z;
}

void roomIndirect(Frame* frame, RoomRecord room, float3 local, float3 normal, out float3 lamp, out float3 sky) {
    uint* cells = frame->roomLight + room.light;
    float3 place = saturate((local + normal * 0.07 - roomCorner(room)) / (room.size - 0.08)) * float3(ROOM_GRID - 1);
    uint3 low = min(uint3(place), ROOM_GRID - 2);
    float3 part = place - float3(low);
    float3 weights = normal * normal;
    bool3 below = normal < 0.0;
    lamp = float3(0.0);
    sky = float3(0.0);
    for (uint corner = 0; corner < 8; corner++) {
        uint3 offset = uint3(corner & 1, (corner >> 1) & 1, corner >> 2);
        float3 share = select(offset == 1, part, 1.0 - part);
        float weight = share.x * share.y * share.z;
        if (weight < 0.002) continue;
        lamp += bakedLight(cells, low + offset, 0, weights, below) * weight;
        sky += bakedLight(cells, low + offset, 1, weights, below) * weight;
    }
}

float2 windowInset(RoomRecord room, float2 p) {
    if (room.spacing > 0.0) p.x -= round(p.x / room.spacing) * room.spacing;
    return float2(room.window.x * 0.5 - abs(p.x), min(p.y - room.sill, room.sill + room.window.y - p.y));
}

float3 lampLight(Frame* frame, RoomRecord room, float3 origin, float3 normal, bool cloth, bool traced, float3 jitter, out float3 toward) {
    toward = room.origin + room.lamp + jitter * LAMP_RADIUS - origin;
    float squared = dot(toward, toward);
    float away = sqrt(max(squared, 1e-4));
    toward /= away;
    float facing = dot(normal, toward);
    facing = cloth ? 0.25 + 0.6 * abs(facing) : saturate(facing);
    if (facing <= 0.0) return float3(0.0);
    float open = traced && !cloth && away > 0.35 ? traceVisibility(frame, origin, toward, away - 0.32, MASK_ROOMS) : 1.0;
    return float3(LAMP_POWER * facing * open / (squared + 0.15));
}

float3 cosineDirection(float3 normal, inout Random random) {
    float2 sample = random.next2();
    float turn = sample.x * 2.0 * PI;
    float z = 1.0 - 2.0 * sample.y;
    float3 ball = float3(sqrt(max(1.0 - z * z, 0.0)) * float2(cos(turn), sin(turn)), z);
    return normalize(normal + ball * 0.999);
}

#endif
