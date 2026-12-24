#include <metal_stdlib>
using namespace metal;

struct Animated {
    packed_float4 rows[3];
    uint packed;
    uint flags;
    uint2 shape;
};

struct Instance {
    packed_float3 columns[4];
    uint options;
    uint mask;
    uint table;
    uint user;
    uint2 shape;
};

struct Job {
    uint2 spare;
    uint count;
};

kernel void convert(device const Animated* source [[buffer(0)]],
                    device Instance* target [[buffer(1)]],
                    constant Job& job [[buffer(3)]],
                    uint index [[thread_position_in_grid]]) {
    if (index >= job.count) return;
    Animated from = source[index];
    Instance to;
    for (int column = 0; column < 4; column++) {
        to.columns[column] = float3(from.rows[0][column], from.rows[1][column], from.rows[2][column]);
    }
    to.options = from.flags >> 24;
    to.mask = from.packed >> 24;
    to.table = 0;
    to.user = from.packed & 0xffffff;
    bool used = to.mask != 0 && any(from.shape != 0);
    to.shape = used ? from.shape : job.spare;
    if (!used) to.mask = 0;
    target[index] = to;
}
