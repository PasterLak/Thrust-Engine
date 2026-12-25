#include "scene.slang"

static const uint TURNS = 8;
static const float FARTHEST = 500.0;

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    SmokeBox box = frame->smoke[push.source];
    uint3 cell = uint3(id.x, id.y % box.count.y, id.y / box.count.y);
    if (any(cell >= box.count)) return;
    if (box.fresh == 0 && (cell.z + box.turn) % TURNS != 0) return;
    float3 middle = box.low + (float3(cell) + 0.5) * box.cell;
    uint walls = 0;
    walls |= traceVisibility(frame, middle, float3(1.0, 0.0, 0.0), box.cell) < 0.5 ? 1 : 0;
    walls |= traceVisibility(frame, middle, float3(0.0, 1.0, 0.0), box.cell) < 0.5 ? 2 : 0;
    walls |= traceVisibility(frame, middle, float3(0.0, 0.0, 1.0), box.cell) < 0.5 ? 4 : 0;
    walls |= traceVisibility(frame, middle, frame->lightDirection, FARTHEST) > 0.5 ? 8 : 0;
    box.walls[cell.x + box.count.x * (cell.y + box.count.y * cell.z)] = walls;
}
