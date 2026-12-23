#include "common.slang"

uint3 scramble(uint3 v) {
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

float3 random3(int3 cell, int period) {
    int3 wrapped = ((cell % period) + period) % period;
    return float3(scramble(uint3(wrapped) + uint(period) * 101u) & 0xffffffu) / 16777215.0;
}

float gradientNoise(float3 p, int period) {
    p *= float(period);
    int3 cell = int3(floor(p));
    float3 f = p - floor(p);
    float3 ease = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float sum = 0.0;
    for (int i = 0; i < 8; i++) {
        int3 corner = int3(i & 1, (i >> 1) & 1, i >> 2);
        float3 slope = random3(cell + corner, period) * 2.0 - 1.0;
        float3 share = lerp(1.0 - ease, ease, float3(corner));
        sum += dot(slope, f - float3(corner)) * share.x * share.y * share.z;
    }
    return sum;
}

float gradientFbm(float3 p, int period) {
    float sum = 0.0;
    float weight = 0.5;
    for (int i = 0; i < 4; i++) {
        sum += gradientNoise(p, period) * weight;
        period *= 2;
        weight *= 0.5;
    }
    return saturate(sum * 1.05 + 0.5);
}

float cells(float3 p, int period) {
    p *= float(period);
    int3 cell = int3(floor(p));
    float nearest = 1.0;
    for (int z = -1; z <= 1; z++) {
        for (int y = -1; y <= 1; y++) {
            for (int x = -1; x <= 1; x++) {
                int3 other = cell + int3(x, y, z);
                float3 away = float3(other) + random3(other, period) - p;
                nearest = min(nearest, dot(away, away));
            }
        }
    }
    return 1.0 - sqrt(nearest);
}

float cellFbm(float3 p, int period) {
    return cells(p, period) * 0.625 + cells(p, period * 2) * 0.25 + cells(p, period * 4) * 0.125;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    uint2 tile = id.xy / NOISE_TILE;
    uint2 local = (id.xy % NOISE_TILE + NOISE_SIDE - 1) % NOISE_SIDE;
    float3 p = (float3(float2(local), float(tile.x + tile.y * NOISE_ROW)) + 0.5) / float(NOISE_SIDE);
    float smooth = gradientFbm(p, 4);
    float billows = cellFbm(p, 4);
    float body = saturate((smooth - (billows - 1.0)) / (2.0 - billows) * 1.5 - 0.42);
    images[frame->cloudNoise][id.xy] = float4(body, cellFbm(p, 6), cellFbm(p, 12), saturate((gradientFbm(p, 2) - 0.5) * 1.5 + 0.5));
}
