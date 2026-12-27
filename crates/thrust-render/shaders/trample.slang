#include "ruts.slang"

float3 trampled(Frame* frame, float4 rows[3], Vertex vertex, out float weight) {
    Tracks* tracks = frame->tracks;
    float4 local = float4(vertex.position, 1.0);
    float2 p = float2(dot(rows[0], local), dot(rows[2], local));
    float tall = max(vertex.position.y + 0.03, 0.0);
    float kept = smoothstep(tracks->reach, tracks->reach * 0.6, length(p - tracks->walker));
    weight = 0.0;
    float2 lean = float2(0.0);
    if (kept <= 0.0) return vertex.position;
    for (uint i = 0; i < tracks->count; i++) {
        Footprint print = tracks->prints[i];
        float2 away = p - print.place;
        if (dot(away, away) > 0.16) continue;
        float2 beside = besideStep(print, p);
        float press = smoothstep(1.0, 0.45, length(beside / float2(0.3, 0.19))) * smoothstep(60.0, 12.0, frame->time - print.time);
        lean += (print.heading * 0.7 + away * 2.5) * press;
        weight = max(weight, press);
    }
    float base = dot(rows[1], float4(vertex.position.x, 0.0, vertex.position.z, 1.0));
    for (uint i = 1; i < PRESSERS; i++) {
        Presser object = tracks->pressers[i];
        float2 away = p - object.place;
        float gap = length(away);
        if (object.radius <= 0.0 || gap > object.radius * 1.4) continue;
        float press = smoothstep(object.radius * 1.4, object.radius * 0.75, gap) * smoothstep(0.45, 0.12, object.height - base);
        lean += away / max(gap, 0.02) * press;
        weight = max(weight, press);
    }
    float2 apart = p - tracks->walker;
    float near = length(apart);
    float shove = smoothstep(0.55, 0.15, near) * tracks->standing * 0.8;
    lean += apart / max(near, 0.02) * shove;
    weight = max(weight, shove) * kept;
    float3 world = float3(p.x, dot(rows[1], local), p.y);
    if (frame->decalNodeCount > 0 && tall > 0.03 + RUT_STUBBLE && rutted(frame, world, 0.0)) weight = 1.0;
    if (weight <= 0.0) return vertex.position;
    lean /= max(length(lean), 0.01);
    float3 along = float3(rows[0].x, rows[1].x, rows[2].x);
    float3 across = float3(rows[0].z, rows[1].z, rows[2].z);
    float2 shift = float2(dot(along.xz, lean) / dot(along.xz, along.xz), dot(across.xz, lean) / dot(across.xz, across.xz));
    float3 moved = vertex.position;
    moved.y -= tall * weight * 0.82;
    moved.xz += shift * (tall * weight * 0.75);
    return moved;
}

float2 besideStep(Footprint print, float2 p) {
    float2 away = p - print.place;
    return float2(dot(away, print.heading), dot(away, float2(-print.heading.y, print.heading.x)));
}

[shader("compute")]
[numthreads(64, 1, 1)]
void main(uint3 id: SV_DispatchThreadID) {
    Frame* frame = push.frame;
    TrampleSlot slot = frame->tracks->slots[push.source];
    GeometryRecord source = frame->geometries[slot.source];
    GeometryRecord target = frame->geometries[slot.geometry];
    if (id.x < slot.vertices) {
        Vertex vertex = source.vertices[id.x];
        float weight;
        float4 rows[3] = frame->instances[slot.instance].rows;
        vertex.position = trampled(frame, rows, vertex, weight);
        target.vertices[id.x] = vertex;
    }
    if (id.x < slot.capacity) {
        for (uint corner = 0; corner < 3; corner++) {
            uint place = id.x * 3 + corner;
            target.indices[place] = id.x < slot.triangles ? source.indices[place] : 0;
        }
    }
}
