#include "history.slang"

static const int GROUP = 16;
static const int SIDE = GROUP + 2;
groupshared float4 colors[SIDE * SIDE];
groupshared float distances[SIDE * SIDE];

[shader("compute")]
[numthreads(16, 16, 1)]
void main(uint3 id: SV_DispatchThreadID, uint3 group: SV_GroupID, uint3 local: SV_GroupThreadID, uint index: SV_GroupIndex) {
    Frame* frame = push.frame;
    float exposure = frame->exposure[0];
    int2 last = int2(frame->size) - 1;
    int2 corner = int2(group.xy) * GROUP - 1;
    for (int place = int(index); place < SIDE * SIDE; place += GROUP * GROUP) {
        int2 pixel = clamp(corner + int2(place % SIDE, place / SIDE), int2(0), last);
        float4 source = images[frame->hdr][pixel];
        colors[place] = float4(toYcocg(toWorking(source.rgb, exposure)), source.a);
        distances[place] = images[frame->depth][pixel].r;
    }
    GroupMemoryBarrierWithGroupSync();
    if (any(id.xy >= frame->outputSize)) return;
    float3 sum = float3(0.0);
    float3 mean = float3(0.0);
    float3 squares = float3(0.0);
    float total = 0.0;
    float closest = 1e9;
    Nearby near;
    near.weight = 0.0;
    near.steady = 1.0;
    near.moving = false;
    near.closest = int2(id.xy);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int place = (int(local.y) + 1 + y) * SIDE + int(local.x) + 1 + x;
            float4 color = colors[place];
            float2 offset = float2(x, y) + frame->jitter;
            float weight = exp(-0.85 * dot(offset, offset));
            sum += color.rgb * weight;
            total += weight;
            near.weight = max(near.weight, weight);
            near.steady = min(near.steady, color.a);
            mean += color.rgb;
            squares += color.rgb * color.rgb;
            float depth = distances[place];
            near.moving |= isMoving(depth);
            if (depth < closest) {
                closest = depth;
                near.closest = clamp(int2(id.xy) + int2(x, y), int2(0), last);
            }
        }
    }
    near.current = sum / total;
    near.mean = mean / 9.0;
    near.deviation = sqrt(max(squares / 9.0 - near.mean * near.mean, 0.0));
    images[frame->resolved][id.xy] = blendHistory(frame, (float2(id.xy) + 0.5) / float2(frame->outputSize), near);
}
