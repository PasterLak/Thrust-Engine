#include "cluster_draw.slang"
#include "interior.slang"

bool passesGlass(Frame* frame, Corner corner) {
    static const float SEEN = 0.22;
    float3 direction = primaryDirection(frame, corner.position.xy / float2(frame->size));
    return hash31(direction * 1511.0 + float(frame->index % 61) * 7.31) < SEEN;
}

Material materialOf(Frame* frame, uint id) {
    RasterHead* head = frame->raster;
    Cluster cluster = head->clusters[head->visible[(id - 1) >> 7].cluster];
    return frame->materials[frame->geometries[cluster.geometry & CLUSTER_GEOMETRY].material];
}

bool passesThin(Frame* frame, Corner corner, uint id, out bool thin) {
    Material material = materialOf(frame, id);
    bool pane = finished(material.finish, FINISH_PANE);
    bool flame = finished(material.finish, FINISH_FLAME);
    thin = pane || flame;
    if (!thin) return true;
    float3 direction = primaryDirection(frame, corner.position.xy / float2(frame->size));
    float noise = hash31(direction * 1511.0 + float(frame->index % 61) * 7.31);
    return pane ? noise < material.verge : flameHeat(frame, corner.uv) * 1.6 > noise;
}
#include "ruts.slang"

[shader("fragment")]
uint main(Corner corner, uint id: SV_PrimitiveID): SV_Target {
    if (CUTOUT) {
        Frame* frame = push.frame;
        bool thin = false;
        if (INTERIOR && !passesThin(frame, corner, id, thin)) discard;
        if (thin) return id;
        float2 ndc = (corner.position.xy + frame->jitter) / float2(frame->size) * 2.0 - 1.0;
        if (corner.albedo == NO_TEXTURE) {
            if ((materialOf(frame, id).flags & FLAG_GRASS) == 0) {
                if (!passesGlass(frame, corner)) discard;
                return id;
            }
            float3 ray = frame->axis + frame->right * (ndc.x * frame->tanX) - frame->up * (ndc.y * frame->tanY);
            if (rutted(frame, frame->eye + ray / corner.position.w, 0.0)) discard;
            return id;
        }
        float distance = length(float3(ndc * float2(frame->tanX, frame->tanY), 1.0)) / corner.position.w;
        float footprint = distance * 2.0 * frame->tanY / float(frame->size.y);
        float lod = clamp(log2(footprint * 1600.0), 0.0, 5.0);
        uint slot = corner.albedo & 0xffff;
        float level = lod - float(int(corner.albedo) >> 16);
        if (textures[NonUniformResourceIndex(slot)].SampleLevel(samplers[0], corner.uv, level).a <= 0.4 - lod * 0.04) discard;
    }
    return id;
}
