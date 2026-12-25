#include "air.slang"

static const uint MOVE = 0;
static const uint MEASURE = 1;
static const uint PRESS = 2;
static const uint CORRECT = 3;
static const uint SHINE = 4;
static const float FASTEST = 40.0;
static const float OVER = 1.75;
static const float SMOLDERS = 0.15;
static const float SWELLS = 0.3;
static const float WARMS = 2.2;

uint2 pack(float4 value) {
    uint4 half = f32tof16(value);
    return half.xz | half.yw << 16;
}

float4 unpack(uint2 value) {
    return f16tof32(uint4(value.x & 0xffff, value.x >> 16, value.y & 0xffff, value.y >> 16));
}

uint place(SmokeBox box, int3 cell) {
    uint3 kept = uint3(clamp(cell, int3(0), int3(box.count) - 1));
    return kept.x + box.count.x * (kept.y + box.count.y * kept.z);
}

bool within(SmokeBox box, int3 cell) {
    return all(cell >= 0) && all(cell < int3(box.count));
}

float3 streamAt(SmokeBox box, int3 cell) {
    return unpack(box.streamBefore[place(box, cell)]).xyz;
}

float4 matterAt(SmokeBox box, int3 cell) {
    return within(box, cell) ? unpack(box.matterBefore[place(box, cell)]) : float4(0.0);
}

float spinAt(SmokeBox box, int3 cell) {
    return unpack(box.streamBefore[place(box, cell)]).w;
}

float3 centered(SmokeBox box, uint2* stream, int3 cell) {
    float3 here = unpack(stream[place(box, cell)]).xyz;
    float x = unpack(stream[place(box, cell - int3(1, 0, 0))]).x;
    float y = unpack(stream[place(box, cell - int3(0, 1, 0))]).y;
    float z = unpack(stream[place(box, cell - int3(0, 0, 1))]).z;
    return (here + float3(x, y, z)) * 0.5;
}

float3 spin(SmokeBox box, uint2* stream, int3 cell) {
    float3 x = centered(box, stream, cell + int3(1, 0, 0)) - centered(box, stream, cell - int3(1, 0, 0));
    float3 y = centered(box, stream, cell + int3(0, 1, 0)) - centered(box, stream, cell - int3(0, 1, 0));
    float3 z = centered(box, stream, cell + int3(0, 0, 1)) - centered(box, stream, cell - int3(0, 0, 1));
    return float3(y.z - z.y, z.x - x.z, x.y - y.x) * (0.5 / box.cell);
}

float3 curling(SmokeBox box, int3 cell) {
    float3 toward;
    for (int axis = 0; axis < 3; axis++) {
        int3 next = cell;
        int3 back = cell;
        next[axis] += 1;
        back[axis] -= 1;
        toward[axis] = spinAt(box, next) - spinAt(box, back);
    }
    float length2 = dot(toward, toward);
    if (length2 < 1e-4) return float3(0.0);
    return cross(toward / sqrt(length2), spin(box, box.streamBefore, cell)) * box.cell;
}

float faceSpeed(SmokeBox box, float3 p, int axis) {
    float3 q = p - 0.5;
    q[axis] -= 0.5;
    float3 base = floor(q);
    float3 part = q - base;
    float sum = 0.0;
    for (int corner = 0; corner < 8; corner++) {
        int3 step = int3(corner & 1, corner >> 1 & 1, corner >> 2);
        float3 share = lerp(1.0 - part, part, float3(step));
        sum += streamAt(box, int3(base) + step)[axis] * share.x * share.y * share.z;
    }
    return sum;
}

float3 speedAt(SmokeBox box, float3 p) {
    return float3(faceSpeed(box, p, 0), faceSpeed(box, p, 1), faceSpeed(box, p, 2));
}

float4 carried(SmokeBox box, float3 p) {
    float3 q = p - 0.5;
    float3 base = floor(q);
    float3 part = q - base;
    float4 sum = float4(0.0);
    for (int corner = 0; corner < 8; corner++) {
        int3 step = int3(corner & 1, corner >> 1 & 1, corner >> 2);
        float3 share = lerp(1.0 - part, part, float3(step));
        sum += matterAt(box, int3(base) + step) * (share.x * share.y * share.z);
    }
    return sum;
}

float3 sourced(SmokeBox box, float3 p, float3 speed, float delta) {
    float3 position = box.low + p * box.cell;
    for (uint i = 0; i < box.sourceCount; i++) {
        SmokeSource source = box.sources[i];
        float share = smoothstep(1.0, 0.4, length(position - source.place) / source.radius);
        speed = lerp(speed, source.velocity, share * saturate(delta * 12.0));
    }
    return speed;
}

void move(Frame* frame, SmokeBox box, int3 cell, float delta) {
    uint index = place(box, cell);
    if (box.fresh != 0) {
        box.stream[index] = uint2(0);
        box.matter[index] = uint2(0);
        box.pressure[index] = 0.0;
        return;
    }
    float pace = delta / box.cell;
    float3 middle = float3(cell) + 0.5;
    float3 speed;
    for (int axis = 0; axis < 3; axis++) {
        float3 p = middle;
        p[axis] += 0.5;
        speed[axis] = faceSpeed(box, p - speedAt(box, p) * pace, axis);
    }
    float4 here = matterAt(box, cell);
    float4 above = matterAt(box, cell + int3(0, 1, 0));
    speed.y += (box.rise * (here.y + above.y) - box.weight * (here.x + above.x)) * 0.5 * delta;
    float3 anchor = (box.low + frame->anchor) * 0.35 + middle * box.cell * 0.9;
    float4 stir = volumeNoise(frame, anchor + float3(0.0, -frame->time * 0.35, frame->time * 0.13));
    float4 other = volumeNoise(frame, anchor.yzx * 1.7 + float3(frame->time * 0.21, 3.1, 0.0));
    float busy = saturate(here.x * 0.5 + here.y);
    speed += (float3(stir.r, stir.a, other.a) - 0.5) * (box.turbulence * busy * delta);
    if (busy > 0.02) speed += curling(box, cell) * (box.curl * delta);
    float2 wind = frame->windHeading * (frame->wind * box.wind);
    speed.xz += (wind - speed.xz) * saturate(delta * 0.4) * step(0.01, box.wind);
    speed = sourced(box, middle, speed, delta);
    uint walls = box.walls[index];
    speed *= float3((walls & 1) == 0, (walls & 2) == 0, (walls & 4) == 0);
    box.stream[index] = pack(float4(clamp(speed, -FASTEST, FASTEST), 0.0));

    float3 drift = (streamAt(box, cell) + float3(streamAt(box, cell - int3(1, 0, 0)).x, streamAt(box, cell - int3(0, 1, 0)).y, streamAt(box, cell - int3(0, 0, 1)).z)) * 0.5;
    float4 matter = carried(box, middle - drift * pace);
    matter.w = 0.0;
    float burnt = matter.y > SMOLDERS ? matter.z * (1.0 - exp(-box.burning * delta)) : 0.0;
    matter.z -= burnt;
    matter.y += burnt * WARMS;
    matter.x += burnt * box.soot;
    matter.w = burnt * SWELLS / max(delta, 1e-3);
    matter.x *= exp(-box.fading * delta);
    matter.y *= exp(-box.cooling * delta * (0.6 + 0.12 * matter.y));
    float3 position = box.low + middle * box.cell;
    for (uint i = 0; i < box.sourceCount; i++) {
        SmokeSource source = box.sources[i];
        float share = smoothstep(1.0, 0.4, length(position - source.place) / source.radius) * delta;
        matter.xyz += float3(source.smoke, source.heat, source.fuel) * share;
    }
    matter = matter.x + matter.y + matter.z < 1e-3 ? float4(0.0) : min(matter, 60.0);
    box.matter[index] = pack(matter);
}

void measure(SmokeBox box, int3 cell) {
    uint index = place(box, cell);
    float3 out = unpack(box.stream[index]).xyz;
    float gain = 0.0;
    for (int axis = 0; axis < 3; axis++) {
        int3 back = cell;
        back[axis] -= 1;
        gain += cell[axis] == 0 ? 0.0 : out[axis] - unpack(box.stream[place(box, back)])[axis];
    }
    box.gain[index] = gain / box.cell - unpack(box.matter[index]).w;
    box.pressure[index] *= 0.9;
}

void press(SmokeBox box, int3 cell, uint side) {
    if ((uint(cell.x + cell.y + cell.z) + side & 1) != 0) return;
    uint index = place(box, cell);
    float sum = 0.0;
    float open = 0.0;
    uint walls = box.walls[index];
    for (int axis = 0; axis < 3; axis++) {
        int3 next = cell;
        int3 back = cell;
        next[axis] += 1;
        back[axis] -= 1;
        if ((walls >> axis & 1) == 0) {
            open += 1.0;
            if (next[axis] < int(box.count[axis])) sum += box.pressure[place(box, next)];
        }
        if (back[axis] < 0) {
            open += 1.0;
        } else if ((box.walls[place(box, back)] >> axis & 1) == 0) {
            open += 1.0;
            sum += box.pressure[place(box, back)];
        }
    }
    if (open == 0.0) return;
    float wanted = (sum - box.gain[index] * box.cell * box.cell) / open;
    box.pressure[index] = lerp(box.pressure[index], wanted, OVER);
}

void correct(SmokeBox box, int3 cell) {
    uint index = place(box, cell);
    float3 speed = unpack(box.stream[index]).xyz;
    float here = box.pressure[index];
    uint walls = box.walls[index];
    for (int axis = 0; axis < 3; axis++) {
        int3 next = cell;
        next[axis] += 1;
        float there = next[axis] < int(box.count[axis]) ? box.pressure[place(box, next)] : 0.0;
        speed[axis] = (walls >> axis & 1) != 0 ? 0.0 : speed[axis] - (there - here) / box.cell;
    }
    box.stream[index] = pack(float4(speed, 0.0));
}

void shine(Frame* frame, SmokeBox box, int3 cell) {
    uint index = place(box, cell);
    float4 matter = unpack(box.matter[index]);
    float3 p = float3(cell) + 0.5;
    float depth = 0.0;
    float stride = 0.9;
    float along = stride;
    for (int step = 0; step < 9; step++) {
        int3 passed = int3(floor(p + frame->lightDirection * along));
        if (!within(box, passed)) break;
        depth += unpack(box.matter[place(box, passed)]).x * stride;
        stride *= 1.4;
        along += stride;
    }
    float3 edges = min(p, float3(box.count) - p);
    float edge = smoothstep(0.0, 4.0, min(edges.x, min(edges.y + 3.0 * step(p.y, float(box.count.y) * 0.5), edges.z)));
    bool sunlit = (box.walls[index] & 8) != 0;
    uint2 tile = uint2(cell.z % box.tiles, cell.z / box.tiles) * box.count.xy + uint2(cell.xy);
    float turning = matter.x + matter.y > 0.01 ? length(spin(box, box.stream, cell)) : 0.0;
    box.stream[index] = pack(float4(unpack(box.stream[index]).xyz, turning));
    images[box.atlas][tile] = float4(matter.x * edge, matter.y * edge, exp(-depth * box.cell), sunlit ? 1.0 : 0.0);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    SmokeBox box = frame->smoke[push.source];
    int3 cell = int3(id.x, id.y % box.count.y, id.y / box.count.y);
    if (!within(box, cell)) return;
    switch (push.stepSize) {
    case MOVE: move(frame, box, cell, box.delta); break;
    case MEASURE: measure(box, cell); break;
    case PRESS: press(box, cell, push.target); break;
    case CORRECT: correct(box, cell); break;
    case SHINE: shine(frame, box, cell); break;
    }
}
