#include "ripples_common.slang"

static const float WAVE_SPEED = 1.7;
static const float LONGEST_STEP = 0.035;
static const float PUSHED = 0.7;
static const int MARGIN = 28;

float4 waterAt(Frame* frame, int2 cell) {
    if (any(cell < 0) || any(cell >= int(RIPPLE_SIDE))) return float4(0.0);
    return images[frame->ripples[1]][cell];
}

float swell(Frame* frame, float2 p, float time) {
    float2 heading = frame->windHeading;
    float along = dot(p, heading);
    float across = dot(p, float2(-heading.y, heading.x));
    return (0.05 + 0.07 * frame->wind) * (sin(time * 1.9 - along * 0.37) + 0.6 * sin(time * 2.9 - along * 0.6 + across * 0.45) + 1.3 * sin(time * 6.3 - along * 1.7));
}

float displaced(Frame* frame, float2 p, float3 place, float radius, float time) {
    float2 away = (p - place.xz) / radius;
    float gap = dot(away, away);
    if (gap > 4.0) return 0.0;
    float depth = clamp(swell(frame, anchored(place).xz, time) - (place.y - frame->home.y) + radius, 0.0, 2.0 * radius);
    return depth * exp(-gap * 1.6) * clamp(0.45 / radius, 1.0, 3.0);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    int2 cell = int2(id.xy) + int2(round((frame->rippleCenter - frame->rippleBefore) / RIPPLE_CELL));
    float4 here = waterAt(frame, cell);
    float4 right = waterAt(frame, cell + int2(1, 0));
    float4 left = waterAt(frame, cell - int2(1, 0));
    float4 up = waterAt(frame, cell + int2(0, 1));
    float4 down = waterAt(frame, cell - int2(0, 1));
    float delta = clamp(frame->delta, 0.0, LONGEST_STEP);
    float bend = right.x + left.x + up.x + down.x - 4.0 * here.x;
    float drag = right.y + left.y + up.y + down.y - 4.0 * here.y;
    float speed = here.y + bend * (WAVE_SPEED * WAVE_SPEED * delta / (RIPPLE_CELL * RIPPLE_CELL)) + drag * min(delta * 1.5, 0.1);
    speed *= exp(-delta * 0.45);
    float height = here.x + speed * delta;
    float foam = (here.z * 0.6 + (right.z + left.z + up.z + down.z) * 0.1) * exp(-delta * 0.35);
    float2 p = frame->rippleCenter + (float2(id.xy) + 0.5 - float(RIPPLE_SIDE) * 0.5) * RIPPLE_CELL;
    for (uint i = 0; i < frame->stirrerCount; i++) {
        Stirrer stirrer = frame->stirrers[i];
        float now = displaced(frame, p, stirrer.place, stirrer.radius, frame->time);
        float before = displaced(frame, p, stirrer.earlier, stirrer.radius, frame->previousTime);
        height += (before - now) * PUSHED;
        float pace = length(stirrer.place.xz - stirrer.earlier.xz) / max(delta, 1e-3);
        foam = max(foam, smoothstep(0.9, 3.0, pace) * saturate(now / stirrer.radius) * smoothstep(0.17, 0.55, stirrer.radius));
    }
    int2 edge = min(int2(id.xy), int(RIPPLE_SIDE) - 1 - int2(id.xy));
    float open = smoothstep(0.0, float(MARGIN), float(min(edge.x, edge.y)));
    float calm = lerp(0.9, 1.0, open);
    images[frame->ripples[0]][id.xy] = float4(clamp(height, -0.4, 0.4) * calm, clamp(speed, -4.0, 4.0) * calm, saturate(foam) * calm, 0.0);
}
