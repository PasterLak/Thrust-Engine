#include "flow_common.slang"

struct Origin {
    uint flow;
    int2 cell;
};

uint flowAt(Frame* frame, int2 cell) {
    if (any(cell < 0) || any(cell >= int2(frame->size))) return EMPTY;
    return between()->field[cell.y * frame->size.x + cell.x];
}

Origin findOrigin(Frame* frame, int2 center) {
    Origin best = { EMPTY, center };
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 cell = center + int2(x, y);
            uint flow = flowAt(frame, cell);
            if (flow < best.flow) best = { flow, cell };
        }
    }
    for (int reach = 2; best.flow == EMPTY && reach <= 16; reach *= 2) {
        uint farthest = 0;
        for (int step = 0; step < 8; step++) {
            float angle = float(step) * PI * 0.25;
            int2 cell = center + int2(round(float2(cos(angle), sin(angle)) * float(reach)));
            uint flow = flowAt(frame, cell);
            if (flow == EMPTY || (flow & ~OLD_FRAME) <= farthest) continue;
            farthest = flow & ~OLD_FRAME;
            best = { flow, cell };
        }
    }
    return best;
}

float3 readPicture(uint slot, float2 uv) {
    return textures[slot].SampleLevel(samplers[1], uv, 0.0).rgb;
}

bool isInside(float2 uv) {
    return all(uv > 0.0) && all(uv < 1.0);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    if (any(id.xy >= frame->outputSize)) return;
    Between* data = between();
    Frame* before = (Frame*)between()->before;
    float2 uv = (float2(id.xy) + 0.5) / float2(frame->outputSize);
    Origin origin = findOrigin(frame, int2(uv * float2(frame->size)));
    int2 source = origin.cell - flowOffset(origin.flow);
    float2 motion = 0.0;
    bool inNow = true;
    bool inOld = true;
    if (origin.flow == EMPTY) {
        motion = images[frame->motion][uint2(uv * float2(frame->size))].rg;
    } else if ((origin.flow & OLD_FRAME) != 0) {
        float2 from = (float2(source) + 0.5) / float2(frame->size);
        float distance = images[frame->previousDepth][uint2(from * float2(before->size))].r;
        float3 position = primaryOrigin(before, from) + primaryDirection(before, from) * distance;
        motion = from - projectNow(frame, position);
        inNow = false;
    } else {
        motion = images[frame->motion][source].rg;
        float distance = images[frame->depth][source].r;
        float expected = seenFrom(frame, frame->previousEye, worldPosition(frame, uint2(source), distance));
        float2 there = clamp(uv + motion * 0.5, 0.0, 0.9999);
        float found = images[frame->previousDepth][uint2(there * float2(before->size))].r;
        inOld = abs(found - expected) < expected * 0.08 + 0.05 || min(found, expected) > FAR * 0.5;
    }
    float2 oldUv = uv + motion * 0.5;
    float2 nowUv = uv - motion * 0.5;
    bool oldInside = isInside(oldUv);
    bool nowInside = isInside(nowUv);
    if (!oldInside && nowInside) { inOld = false; inNow = true; }
    if (!nowInside && oldInside) { inNow = false; inOld = true; }
    float3 old = readPicture(data->old, oldUv);
    float3 now = readPicture(data->now, nowUv);
    float3 color = inOld && inNow ? (old + now) * 0.5 : inOld ? old : now;
    images[data->result][id.xy] = float4(withPanel(frame, data->panel, id.xy, color), 1.0);
}
