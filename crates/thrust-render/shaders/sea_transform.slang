#include "sampling.slang"
#include "sea_common.slang"

static const uint HALF = SEA_SIDE / 2;

groupshared float4 first[SEA_SIDE];
groupshared float4 second[SEA_SIDE];

float2 times(float2 a, float2 b) {
    return float2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

float2 quarter(float2 a) {
    return float2(-a.y, a.x);
}

float2 gaussian(uint2 cell, uint layer) {
    Random random = Random(cell, layer, 71);
    float2 u = random.next2();
    return sqrt(-2.0 * log(max(u.x, 1e-6))) * float2(cos(2.0 * PI * u.y), sin(2.0 * PI * u.y));
}

float2 waveNumber(uint2 cell, uint layer) {
    return (float2(cell) - float(HALF)) * (2.0 * PI / SEA_TILES[layer]);
}

float2 stillWave(Frame* frame, uint2 cell, uint layer) {
    if (any(cell == 0)) return float2(0.0);
    float2 k = waveNumber(cell, layer);
    float size = length(k);
    if (size < SEA_SPLITS[layer] || size >= SEA_SPLITS[layer + 1]) return float2(0.0);
    float2 heading = turned(frame->windHeading, SEA_TURNS[layer]);
    float facing = dot(k / size, heading);
    float spread = lerp(facing > 0.0 ? 2.0 / PI * facing * facing : 0.0, 0.5 / PI, saturate(0.12 + 0.12 * log2(max(size, 1.0))));
    float peak = 2.0 * PI / (2.0 + 13.0 * frame->wind);
    float grown = exp(-1.25 * pow(peak / size, 2.0)) * exp(-pow(size / 260.0, 2.0));
    float density = seaSteepness(frame) / log(2.0) * grown * spread / pow(size, 4.0);
    float step = 2.0 * PI / SEA_TILES[layer];
    return gaussian(cell, layer) * sqrt(density * 0.5) * step;
}

void spectrum(Frame* frame, uint2 cell, uint layer, out float4 a, out float4 b) {
    float2 k = waveNumber(cell, layer);
    float size = max(length(k), 1e-4);
    float turn = frame->time * sqrt(9.81 * size + 0.000074 * size * size * size);
    float2 spin = float2(cos(turn), -sin(turn));
    float2 with = stillWave(frame, cell, layer);
    float2 against = stillWave(frame, (SEA_SIDE - cell) % SEA_SIDE, layer) * float2(1.0, -1.0);
    float2 height = times(with, spin) + times(against, float2(spin.x, -spin.y));
    float2 turnedHeight = quarter(height);
    a.xy = height + quarter(turnedHeight * k.x);
    a.zw = turnedHeight * k.y + quarter(-turnedHeight * (k.x / size));
    b.xy = -turnedHeight * (k.y / size) + quarter(height * (k.x * k.x / size));
    b.zw = height * (k.y * k.y / size) + quarter(height * (k.x * k.y / size));
}

void combine(uint low, uint high, float2 twiddle) {
    float4 a = first[high];
    float4 b = second[high];
    a = float4(times(a.xy, twiddle), times(a.zw, twiddle));
    b = float4(times(b.xy, twiddle), times(b.zw, twiddle));
    float4 c = first[low];
    float4 d = second[low];
    first[low] = c + a;
    first[high] = c - a;
    second[low] = d + b;
    second[high] = d - b;
}

[shader("compute")]
[numthreads(128, 1, 1)]
void main(uint3 group: SV_GroupID, uint3 thread: SV_GroupThreadID) {
    Frame* frame = push.frame;
    uint layer = group.y;
    uint line = group.x;
    bool columns = push.stepSize != 0;
    uint corner = layer * SEA_SIDE;
    for (uint part = 0; part < 2; part++) {
        uint index = thread.x * 2 + part;
        uint place = reversebits(index) >> 24;
        float4 a, b;
        if (columns) {
            a = images[frame->seaWork[0]][uint2(line, corner + place)];
            b = images[frame->seaWork[1]][uint2(line, corner + place)];
        } else {
            spectrum(frame, uint2(place, line), layer, a, b);
        }
        first[index] = a;
        second[index] = b;
    }
    for (uint stage = 0; stage < 8; stage++) {
        GroupMemoryBarrierWithGroupSync();
        uint span = 1u << stage;
        uint offset = thread.x & (span - 1);
        uint low = ((thread.x >> stage) << (stage + 1)) + offset;
        float angle = PI * float(offset) / float(span);
        combine(low, low + span, float2(cos(angle), sin(angle)));
    }
    GroupMemoryBarrierWithGroupSync();
    for (uint part = 0; part < 2; part++) {
        uint index = thread.x * 2 + part;
        uint2 pixel = columns ? uint2(line, corner + index) : uint2(index, corner + line);
        float sign = (index & 1) != 0 ? -1.0 : 1.0;
        images[frame->seaWork[0]][pixel] = first[index] * sign;
        images[frame->seaWork[1]][pixel] = second[index] * sign;
    }
}
